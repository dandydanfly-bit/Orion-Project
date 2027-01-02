//! Audio Engine (`cpal` + local RMS VAD + in-memory WAV + multilingual STT: id, en, zh, tl).
//! Hard-Mute guarantee (`docs/SECURITY_PRIVACY.md` §4): the `cpal::Stream` is completely
//! dropped when recording stops or Snooze activates so the OS hardware mic LED turns off.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hound::{SampleFormat, WavSpec, WavWriter};
use regex::Regex;
use reqwest::multipart::{Form, Part};
use serde_json::{json, Value};
use std::sync::LazyLock;
use tauri::{AppHandle, Emitter};

use crate::state::{AppState, OrionStatus, ProviderConfig, ProviderKind, VoiceMode, EVENT_PILL_PREFILL, EVENT_VOICE_TRANSCRIPT};

const MAX_RECORD_SECONDS: usize = 90;
const VAD_RMS_THRESHOLD: f32 = 0.012;
const CONTINUOUS_SPEECH_START_RMS: f32 = 0.028;
const CONTINUOUS_SILENCE_STOP_RMS: f32 = 0.016;
const CONTINUOUS_MIN_SPEECH_FRAMES: u32 = 2; // >= 160ms continuous energy to ignore clicks/bumps
const CONTINUOUS_MIN_UTTERANCE_SECS: f32 = 0.45;
const CONTINUOUS_SILENCE_ENDPOINT_MS: u64 = 1050;
const CONTINUOUS_MAX_UTTERANCE_SECS: f32 = 12.0;

static RE_WAKE_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:hey|hei|hai|halo|helo|hi|ok|oke)\s+(?:orion|rion|orian|orin|oryon|o\s+rion)\b[,.:!?\s-]*(.*)",
    )
    .expect("valid wake regex")
});

static RE_DIRECT_ORION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:orion|rion|orian|oryon)\b[,.:!?\s-]+(.+)").expect("valid direct regex")
});

/// Parses wake-word utterances including Indonesian phonetic variants ("Hai Rion", "Hey Orion").
/// Returns `Some(command)` when matched (`command` may be empty if the user only called Orion's name).
pub fn parse_wake_phrase(raw: &str) -> Option<String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return None;
    }
    if let Some(caps) = RE_WAKE_PHRASE.captures(clean) {
        return Some(caps.get(1).map(|m| m.as_str().trim()).unwrap_or("").to_string());
    }
    if let Some(caps) = RE_DIRECT_ORION.captures(clean) {
        return Some(caps.get(1).map(|m| m.as_str().trim()).unwrap_or("").to_string());
    }
    None
}

/// Filters common Whisper silence hallucinations & non-target script noise (e.g. Japanese kana
/// `"どうぞ"` or `"Totto."`) so ambient room noise never triggers Orion.
pub fn is_whisper_hallucination(raw: &str) -> bool {
    // Reject Japanese Hiragana/Katakana or Korean Hangul hallucinations from ambient noise.
    if raw.chars().any(|c| {
        ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{AC00}'..='\u{D7AF}').contains(&c)
    }) {
        return true;
    }

    let clean = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | '-' | '…' | '"' | '\''))
        .trim()
        .to_ascii_lowercase();
    if clean.chars().count() < 3 {
        return true;
    }
    matches!(
        clean.as_str(),
        "terima kasih"
            | "terimakasih"
            | "terima kasih banyak"
            | "thank you"
            | "thanks"
            | "thanks for watching"
            | "thank you for watching"
            | "subtitles by"
            | "totto"
            | "toto"
            | "mbc"
            | "you"
            | "bye"
            | "amara.org"
            | "subscribe"
            | "selamat menonton"
            | "sampai jumpa"
    )
}

enum AudioCmd {
    Stop(mpsc::Sender<Result<RecordedAudio, String>>),
    Abort,
}

#[derive(Debug, Clone)]
pub struct RecordedAudio {
    pub wav_bytes: Vec<u8>,
    pub sample_rate: u32,
    pub duration_secs: f32,
    pub has_speech: bool,
}

/// Manages an active Push-to-Talk microphone capture on a dedicated thread so `cpal::Stream`
/// stays cleanly owned and hard-dropped on stop/mute across all platforms.
pub struct AudioRecorder {
    active_tx: Mutex<Option<mpsc::Sender<AudioCmd>>>,
}

impl Default for AudioRecorder {
    fn default() -> Self {
        Self {
            active_tx: Mutex::new(None),
        }
    }
}

impl AudioRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_recording(&self) -> bool {
        self.active_tx.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn start(&self) -> Result<(), String> {
        let mut guard = self
            .active_tx
            .lock()
            .map_err(|_| "Audio recorder mutex poisoned".to_string())?;
        if guard.is_some() {
            return Ok(());
        }

        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCmd>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();

        thread::Builder::new()
            .name("orion-audio-capture".to_string())
            .spawn(move || {
                let host = cpal::default_host();
                let Some(device) = host.default_input_device() else {
                    let _ = ready_tx.send(Err("Tidak ada mikrofon terdeteksi.".to_string()));
                    return;
                };
                let default_cfg = match device.default_input_config() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("Gagal membaca konfigurasi mic: {e}")));
                        return;
                    }
                };

                let sample_rate = default_cfg.sample_rate().0;
                let channels = default_cfg.channels() as usize;
                let max_samples = sample_rate as usize * MAX_RECORD_SECONDS;
                let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::with_capacity(
                    sample_rate as usize * 5,
                )));

                let buf_f32 = samples.clone();
                let buf_i16 = samples.clone();
                let buf_u16 = samples.clone();
                let buf_i32 = samples.clone();
                let err_fn = |err| eprintln!("[Orion Audio] Stream error: {err}");

                let stream_res = match default_cfg.sample_format() {
                    cpal::SampleFormat::F32 => device.build_input_stream(
                        &default_cfg.into(),
                        move |data: &[f32], _| {
                            if let Ok(mut buf) = buf_f32.lock() {
                                if buf.len() >= max_samples {
                                    return;
                                }
                                for frame in data.chunks(channels.max(1)) {
                                    let mono = frame.iter().copied().sum::<f32>()
                                        / frame.len().max(1) as f32;
                                    buf.push(mono);
                                }
                            }
                        },
                        err_fn,
                        None,
                    ),
                    cpal::SampleFormat::I16 => device.build_input_stream(
                        &default_cfg.into(),
                        move |data: &[i16], _| {
                            if let Ok(mut buf) = buf_i16.lock() {
                                if buf.len() >= max_samples {
                                    return;
                                }
                                for frame in data.chunks(channels.max(1)) {
                                    let mono = frame
                                        .iter()
                                        .map(|&s| s as f32 / i16::MAX as f32)
                                        .sum::<f32>()
                                        / frame.len().max(1) as f32;
                                    buf.push(mono);
                                }
                            }
                        },
                        err_fn,
                        None,
                    ),
                    cpal::SampleFormat::U16 => device.build_input_stream(
                        &default_cfg.into(),
                        move |data: &[u16], _| {
                            if let Ok(mut buf) = buf_u16.lock() {
                                if buf.len() >= max_samples {
                                    return;
                                }
                                for frame in data.chunks(channels.max(1)) {
                                    let mono = frame
                                        .iter()
                                        .map(|&s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0)
                                        .sum::<f32>()
                                        / frame.len().max(1) as f32;
                                    buf.push(mono);
                                }
                            }
                        },
                        err_fn,
                        None,
                    ),
                    cpal::SampleFormat::I32 => device.build_input_stream(
                        &default_cfg.into(),
                        move |data: &[i32], _| {
                            if let Ok(mut buf) = buf_i32.lock() {
                                if buf.len() >= max_samples {
                                    return;
                                }
                                for frame in data.chunks(channels.max(1)) {
                                    let mono = frame
                                        .iter()
                                        .map(|&s| s as f32 / i32::MAX as f32)
                                        .sum::<f32>()
                                        / frame.len().max(1) as f32;
                                    buf.push(mono);
                                }
                            }
                        },
                        err_fn,
                        None,
                    ),
                    other => {
                        let _ = ready_tx.send(Err(format!("Format audio belum didukung: {other:?}")));
                        return;
                    }
                };

                let stream = match stream_res {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("Gagal membuka stream mic: {e}")));
                        return;
                    }
                };

                if let Err(e) = stream.play() {
                    let _ = ready_tx.send(Err(format!("Gagal memulai rekaman mic: {e}")));
                    return;
                }

                let _ = ready_tx.send(Ok(()));

                match cmd_rx.recv() {
                    Ok(AudioCmd::Stop(reply)) => {
                        // Drop stream FIRST so OS microphone hardware turns off immediately.
                        drop(stream);
                        let raw = samples
                            .lock()
                            .map(|mut v| std::mem::take(&mut *v))
                            .unwrap_or_default();
                        let _ = reply.send(encode_wav_in_memory(&raw, sample_rate));
                    }
                    _ => {
                        drop(stream);
                    }
                }
            })
            .map_err(|e| format!("Gagal spawn audio thread: {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {
                *guard = Some(cmd_tx);
                Ok(())
            }
            Ok(Err(e)) => Err(e),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                Err("Inisialisasi mikrofon timeout (5 detik). Periksa izin/driver mic OS.".to_string())
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("Audio thread berhenti sebelum siap.".to_string())
            }
        }
    }

    pub fn stop(&self) -> Result<RecordedAudio, String> {
        let tx = self
            .active_tx
            .lock()
            .map_err(|_| "Audio recorder mutex poisoned".to_string())?
            .take()
            .ok_or_else(|| "Mikrofon sedang tidak merekam.".to_string())?;

        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(AudioCmd::Stop(reply_tx))
            .map_err(|_| "Audio thread sudah berhenti.".to_string())?;

        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Timeout/gagal menerima hasil rekaman audio.".to_string())?
    }

    /// Hard-mutes and drops any active microphone stream immediately (used on Snooze/Quit).
    pub fn hard_mute(&self) {
        if let Ok(mut guard) = self.active_tx.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(AudioCmd::Abort);
            }
        }
    }
}

/// Computes RMS amplitude for lightweight local VAD (prevents sending silent recordings).
pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

pub fn encode_wav_in_memory(samples: &[f32], sample_rate: u32) -> Result<RecordedAudio, String> {
    if samples.is_empty() {
        return Err("Rekaman audio kosong.".to_string());
    }
    let duration_secs = samples.len() as f32 / sample_rate.max(1) as f32;
    let rms = compute_rms(samples);
    let has_speech = rms >= VAD_RMS_THRESHOLD && duration_secs >= 0.25;

    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };

    let mut bytes = Vec::with_capacity(samples.len() * 2 + 44);
    {
        let mut cursor = Cursor::new(&mut bytes);
        let mut writer =
            WavWriter::new(&mut cursor, spec).map_err(|e| format!("WAV writer error: {e}"))?;
        for &s in samples {
            let clamped = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer
                .write_sample(clamped)
                .map_err(|e| format!("WAV sample error: {e}"))?;
        }
        writer
            .finalize()
            .map_err(|e| format!("WAV finalize error: {e}"))?;
    }

    Ok(RecordedAudio {
        wav_bytes: bytes,
        sample_rate,
        duration_secs,
        has_speech,
    })
}

/// Builds a concise multilingual STT prompt hint for our 4 target languages (`id`, `en`, `zh`, `tl`).
pub fn build_stt_prompt_hint(langs: &[String]) -> String {
    let mut labels = Vec::new();
    for code in langs {
        match code.as_str() {
            "id" => labels.push("Bahasa Indonesia"),
            "en" => labels.push("English"),
            "zh" => labels.push("Mandarin 中文"),
            "tl" => labels.push("Tagalog"),
            _ => {}
        }
    }
    if labels.is_empty() {
        "Multilingual speech: Bahasa Indonesia, English, Mandarin 中文, Tagalog.".to_string()
    } else {
        format!(
            "Prioritize natural transcription (including code-switching) in: {}.",
            labels.join(", ")
        )
    }
}

/// Transcribes in-memory WAV bytes using either Gemini native audio or Whisper API (Groq / OpenAI).
pub async fn transcribe_audio(
    provider_cfg: &ProviderConfig,
    api_key: &str,
    audio: RecordedAudio,
    voice_languages: &[String],
) -> Result<String, String> {
    if !audio.has_speech {
        return Err("Tidak terdeteksi suara yang cukup jelas (VAD lokal).".to_string());
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;

    let hint = build_stt_prompt_hint(voice_languages);

    match provider_cfg.kind {
        ProviderKind::Gemini => {
            // Auto-avoid retired gemini-2.5-flash if still present in an old config.
            let stt_model = if provider_cfg.model.eq_ignore_ascii_case("gemini-2.5-flash") {
                "gemini-3.5-flash-lite"
            } else {
                provider_cfg.model.as_str()
            };
            let url = format!(
                "{}/models/{}:generateContent",
                provider_cfg.base_url.trim_end_matches('/'),
                stt_model
            );
            let b64 = BASE64_STANDARD.encode(&audio.wav_bytes);
            let payload = json!({
                "contents": [{
                    "role": "user",
                    "parts": [
                        {
                            "inline_data": {
                                "mime_type": "audio/wav",
                                "data": b64
                            }
                        },
                        {
                            "text": format!("Transcribe this audio verbatim into plain text only, without explanations. {hint}")
                        }
                    ]
                }]
            });

            let res = client
                .post(&url)
                .header("x-goog-api-key", api_key)
                .json(&payload)
                .send()
                .await
                .map_err(|e| format!("Gemini STT gagal: {e}"))?;

            if !res.status().is_success() {
                let code = res.status().as_u16();
                let body = res.text().await.unwrap_or_default();
                return Err(format!("Gemini STT error ({code}): {}", body.chars().take(200).collect::<String>()));
            }

            let val: Value = res.json().await.map_err(|e| e.to_string())?;
            let text = val
                .get("candidates")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.get(0))
                .and_then(|p| p.get("text"))
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .trim()
                .to_string();

            if text.is_empty() {
                return Err("Transkripsi kosong.".to_string());
            }
            Ok(text)
        }
        ProviderKind::OpenAiCompat => {
            let model = if provider_cfg.id == "groq" {
                "whisper-large-v3-turbo"
            } else {
                "whisper-1"
            };
            let url = format!(
                "{}/audio/transcriptions",
                provider_cfg.base_url.trim_end_matches('/')
            );
            let part = Part::bytes(audio.wav_bytes)
                .file_name("orion_voice.wav")
                .mime_str("audio/wav")
                .map_err(|e| e.to_string())?;
            let primary_lang = voice_languages
                .first()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| matches!(s.as_str(), "id" | "en" | "zh" | "tl"))
                .unwrap_or_else(|| "id".to_string());
            let form = Form::new()
                .text("model", model.to_string())
                .text("language", primary_lang)
                .text("prompt", hint)
                .part("file", part);

            let res = client
                .post(&url)
                .bearer_auth(api_key)
                .multipart(form)
                .send()
                .await
                .map_err(|e| format!("Whisper STT gagal: {e}"))?;

            if !res.status().is_success() {
                let code = res.status().as_u16();
                let body = res.text().await.unwrap_or_default();
                return Err(format!("Whisper STT error ({code}): {}", body.chars().take(200).collect::<String>()));
            }

            let val: Value = res.json().await.map_err(|e| e.to_string())?;
            let text = val
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                return Err("Transkripsi kosong.".to_string());
            }
            Ok(text)
        }
        _ => Err("Provider STT belum tersedia; gunakan API key Groq, OpenAI, atau Gemini.".to_string()),
    }
}

/// Captures ONE complete spoken utterance using real-time RMS VAD + auto-endpointing (1.05s silence)
/// directly via native `cpal` (100% independent of broken WebView2 SpeechRecognition).
/// Immediately drops `cpal::Stream` whenever `cancel` becomes true (Hard-Mute guarantee).
fn capture_one_utterance_blocking(
    cancel: Arc<AtomicBool>,
    on_speech_start: impl Fn() + Send + 'static,
) -> Result<Option<RecordedAudio>, String> {
    let host = cpal::default_host();
    let Some(device) = host.default_input_device() else {
        return Err("Tidak ada mikrofon terdeteksi.".to_string());
    };
    let default_cfg = device
        .default_input_config()
        .map_err(|e| format!("Gagal membaca konfigurasi mic: {e}"))?;

    let sample_rate = default_cfg.sample_rate().0;
    let channels = default_cfg.channels() as usize;
    let incoming: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::with_capacity(sample_rate as usize)));

    let b_f32 = incoming.clone();
    let b_i16 = incoming.clone();
    let b_u16 = incoming.clone();
    let b_i32 = incoming.clone();
    let err_fn = |err| eprintln!("[Orion Continuous Audio] Stream error: {err}");

    let stream = match default_cfg.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &default_cfg.into(),
            move |data: &[f32], _| {
                if let Ok(mut buf) = b_f32.lock() {
                    for frame in data.chunks(channels.max(1)) {
                        let mono = frame.iter().copied().sum::<f32>() / frame.len().max(1) as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            &default_cfg.into(),
            move |data: &[i16], _| {
                if let Ok(mut buf) = b_i16.lock() {
                    for frame in data.chunks(channels.max(1)) {
                        let mono = frame
                            .iter()
                            .map(|&s| s as f32 / i16::MAX as f32)
                            .sum::<f32>()
                            / frame.len().max(1) as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            &default_cfg.into(),
            move |data: &[u16], _| {
                if let Ok(mut buf) = b_u16.lock() {
                    for frame in data.chunks(channels.max(1)) {
                        let mono = frame
                            .iter()
                            .map(|&s| (s as f32 / u16::MAX as f32) * 2.0 - 1.0)
                            .sum::<f32>()
                            / frame.len().max(1) as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I32 => device.build_input_stream(
            &default_cfg.into(),
            move |data: &[i32], _| {
                if let Ok(mut buf) = b_i32.lock() {
                    for frame in data.chunks(channels.max(1)) {
                        let mono = frame
                            .iter()
                            .map(|&s| s as f32 / i32::MAX as f32)
                            .sum::<f32>()
                            / frame.len().max(1) as f32;
                        buf.push(mono);
                    }
                }
            },
            err_fn,
            None,
        ),
        other => return Err(format!("Format audio belum didukung: {other:?}")),
    }
    .map_err(|e| format!("Gagal membuka stream mic kontinu: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Gagal memulai stream mic kontinu: {e}"))?;

    let pre_roll_cap = (sample_rate as usize) / 3; // ~330ms pre-roll so first syllable is never clipped
    let max_samples = (sample_rate as f32 * CONTINUOUS_MAX_UTTERANCE_SECS) as usize;
    let mut pre_roll: Vec<f32> = Vec::with_capacity(pre_roll_cap);
    let mut utterance: Vec<f32> = Vec::new();
    let mut speaking = false;
    let mut speech_streak: u32 = 0;
    let mut silence_since: Option<Instant> = None;

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(stream);
            return Ok(None);
        }

        thread::sleep(Duration::from_millis(80));

        let chunk = incoming
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default();
        if chunk.is_empty() {
            continue;
        }

        let rms = compute_rms(&chunk);
        if !speaking {
            pre_roll.extend_from_slice(&chunk);
            if pre_roll.len() > pre_roll_cap {
                let excess = pre_roll.len() - pre_roll_cap;
                pre_roll.drain(..excess);
            }
            if rms >= CONTINUOUS_SPEECH_START_RMS {
                speech_streak += 1;
                if speech_streak >= CONTINUOUS_MIN_SPEECH_FRAMES {
                    speaking = true;
                    speech_streak = 0;
                    silence_since = None;
                    utterance.extend_from_slice(&pre_roll);
                    pre_roll.clear();
                    on_speech_start();
                }
            } else {
                speech_streak = 0;
            }
        } else {
            utterance.extend_from_slice(&chunk);
            if rms < CONTINUOUS_SILENCE_STOP_RMS {
                let start = silence_since.get_or_insert_with(Instant::now);
                if start.elapsed() >= Duration::from_millis(CONTINUOUS_SILENCE_ENDPOINT_MS) {
                    break;
                }
            } else {
                silence_since = None;
            }
            if utterance.len() >= max_samples {
                break;
            }
        }
    }

    // Hard-drop stream before encoding/network STT.
    drop(stream);

    if utterance.is_empty() {
        return Ok(None);
    }
    let wav = encode_wav_in_memory(&utterance, sample_rate)?;
    if !wav.has_speech || wav.duration_secs < CONTINUOUS_MIN_UTTERANCE_SECS {
        return Ok(None);
    }
    Ok(Some(wav))
}

/// Spawns the native Rust `cpal` Continuous Voice Engine for `Full Mic On` & `Hey Orion` modes.
/// Automatically starts/stops the hardware mic stream based on Settings, Snooze, and PTT state.
pub fn spawn_continuous_voice_loop(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(300)).await;

            let (enabled, mode, snoozed, busy, langs, providers, active_id) = {
                let guard = state.inner.read().await;
                (
                    guard.preferences.voice_listening_enabled,
                    guard.preferences.voice_mode,
                    guard.is_snoozed(),
                    guard.active_activity.is_some(),
                    guard.preferences.voice_languages.clone(),
                    guard.providers.clone(),
                    guard.preferences.active_provider_id.clone(),
                )
            };

            if !enabled
                || snoozed
                || busy
                || state.emergency_stop.load(Ordering::Relaxed)
                || state.audio.is_recording()
                || !matches!(mode, VoiceMode::WakeWord | VoiceMode::FullMic)
            {
                continue;
            }

            // Find a genuinely STT-capable provider with a saved API key (Gemini, Groq, or OpenAI).
            // Never send Whisper multipart audio to OpenRouter / DeepSeek / xAI / Cerebras!
            let is_stt_supported = |p: &ProviderConfig| -> bool {
                p.kind == ProviderKind::Gemini
                    || (p.kind == ProviderKind::OpenAiCompat
                        && matches!(p.id.as_str(), "groq" | "openai"))
            };
            let stt_candidate = providers
                .iter()
                .find(|p| {
                    p.id == active_id
                        && is_stt_supported(p)
                        && crate::storage::keychain::has_api_key(&p.id)
                })
                .or_else(|| {
                    ["groq", "openai", "gemini"].iter().find_map(|id| {
                        providers
                            .iter()
                            .find(|p| p.id == *id && crate::storage::keychain::has_api_key(&p.id))
                    })
                })
                .cloned();

            let Some(stt_cfg) = stt_candidate else {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            let Ok(Some(api_key)) = crate::storage::keychain::load_api_key(&stt_cfg.id) else {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };

            let cancel = Arc::new(AtomicBool::new(false));
            let cancel_watcher = cancel.clone();
            let state_watcher = state.clone();
            let watcher_handle = tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    if cancel_watcher.load(Ordering::Relaxed) {
                        break;
                    }
                    let stop_now = {
                        let guard = state_watcher.inner.read().await;
                        state_watcher.emergency_stop.load(Ordering::Relaxed)
                            || !guard.preferences.voice_listening_enabled
                            || guard.is_snoozed()
                            || state_watcher.audio.is_recording()
                            || !matches!(
                                guard.preferences.voice_mode,
                                VoiceMode::WakeWord | VoiceMode::FullMic
                            )
                    };
                    if stop_now {
                        cancel_watcher.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            });

            let app_speech = app.clone();
            let state_speech = state.clone();
            let cancel_cap = cancel.clone();
            let captured = tokio::task::spawn_blocking(move || {
                capture_one_utterance_blocking(cancel_cap, move || {
                    let app_c = app_speech.clone();
                    let st_c = state_speech.clone();
                    tauri::async_runtime::spawn(async move {
                        st_c.set_activity(&app_c, Some(OrionStatus::Listening), None)
                            .await;
                    });
                })
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));

            cancel.store(true, Ordering::Relaxed);
            watcher_handle.abort();

            let wav = match captured {
                Ok(Some(w)) => w,
                Ok(None) => {
                    // Clear Listening indicator if it was set.
                    let is_listening = {
                        state.inner.read().await.active_activity == Some(OrionStatus::Listening)
                    };
                    if is_listening {
                        state.set_activity(&app, None, None).await;
                    }
                    continue;
                }
                Err(err) => {
                    eprintln!("[Orion Continuous Voice] {err}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            };

            // Transcribe via Groq Whisper / Gemini STT.
            let text_res = transcribe_audio(&stt_cfg, &api_key, wav, &langs).await;
            let is_listening = {
                state.inner.read().await.active_activity == Some(OrionStatus::Listening)
            };
            if is_listening {
                state.set_activity(&app, None, None).await;
            }

            let Ok(transcript) = text_res else {
                continue;
            };
            if is_whisper_hallucination(&transcript) {
                continue;
            }

            match mode {
                VoiceMode::FullMic => {
                    // Strip optional wake phrase if user happened to say "Orion, ..." anyway.
                    let final_cmd = match parse_wake_phrase(&transcript) {
                        Some(cmd) if !cmd.is_empty() => cmd,
                        _ => transcript,
                    };
                    crate::show_pill_internal(&app);
                    let _ = app.emit(EVENT_VOICE_TRANSCRIPT, final_cmd);
                    // Brief cooldown while Pill dispatches & starts Thinking so we don't double-capture.
                    tokio::time::sleep(Duration::from_millis(900)).await;
                }
                VoiceMode::WakeWord => {
                    if let Some(cmd) = parse_wake_phrase(&transcript) {
                        crate::show_pill_internal(&app);
                        if cmd.chars().count() >= 2 {
                            let _ = app.emit(EVENT_VOICE_TRANSCRIPT, cmd);
                        } else {
                            let _ = app.emit(EVENT_PILL_PREFILL, String::new());
                        }
                        tokio::time::sleep(Duration::from_millis(900)).await;
                    }
                }
                VoiceMode::PushToTalk => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_indonesian_phonetic_wake_variants() {
        assert_eq!(
            parse_wake_phrase("Hai Rion, buka Microsoft Edge").as_deref(),
            Some("buka Microsoft Edge")
        );
        assert_eq!(
            parse_wake_phrase("Hey Orion cari berita CNN").as_deref(),
            Some("cari berita CNN")
        );
        assert_eq!(parse_wake_phrase("Halo Orin").as_deref(), Some(""));
        assert!(parse_wake_phrase("cuaca hari ini cerah").is_none());
    }

    #[test]
    fn filters_whisper_silence_hallucinations() {
        assert!(is_whisper_hallucination("Terima kasih."));
        assert!(is_whisper_hallucination("Thank you."));
        assert!(is_whisper_hallucination("どうぞ"));
        assert!(is_whisper_hallucination("Totto."));
        assert!(is_whisper_hallucination("..."));
        assert!(!is_whisper_hallucination("buka video di beranda youtube"));
    }

    #[test]
    fn encodes_in_memory_wav_and_detects_speech_energy() {
        let silent = vec![0.0f32; 8000];
        let wav_silent = encode_wav_in_memory(&silent, 16000).expect("silent wav");
        assert!(!wav_silent.has_speech);
        assert_eq!(&wav_silent.wav_bytes[0..4], b"RIFF");

        let tone: Vec<f32> = (0..16000)
            .map(|i| (i as f32 * 0.08).sin() * 0.25)
            .collect();
        let wav_tone = encode_wav_in_memory(&tone, 16000).expect("tone wav");
        assert!(wav_tone.has_speech);
        assert!(wav_tone.duration_secs > 0.9);
    }

    #[test]
    fn builds_four_language_prompt_hint() {
        let hint = build_stt_prompt_hint(&[
            "id".to_string(),
            "en".to_string(),
            "zh".to_string(),
            "tl".to_string(),
        ]);
        assert!(hint.contains("Bahasa Indonesia"));
        assert!(hint.contains("English"));
        assert!(hint.contains("Mandarin"));
        assert!(hint.contains("Tagalog"));
    }
}
