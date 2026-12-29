//! Audio Engine (`cpal` + local RMS VAD + in-memory WAV + multilingual STT: id, en, zh, tl).
//! Hard-Mute guarantee (`docs/SECURITY_PRIVACY.md` §4): the `cpal::Stream` is completely
//! dropped when recording stops or Snooze activates so the OS hardware mic LED turns off.

use std::io::Cursor;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hound::{SampleFormat, WavSpec, WavWriter};
use reqwest::multipart::{Form, Part};
use serde_json::{json, Value};

use crate::state::{ProviderConfig, ProviderKind};

const MAX_RECORD_SECONDS: usize = 90;
const VAD_RMS_THRESHOLD: f32 = 0.008;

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
            let url = format!(
                "{}/models/{}:generateContent",
                provider_cfg.base_url.trim_end_matches('/'),
                provider_cfg.model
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
            let form = Form::new()
                .text("model", model.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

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
