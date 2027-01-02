//! Proactive Pair-Mode Engine & Anti-Clippy Cooldown State Machine (`docs/PRD.md` FR-06).
//! Gently detects error/stuck contexts without stealing focus and enforces strict cooldowns.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::privacy::ActiveWindowInfo;
use crate::state::{AppState, CoreState, CursorMode};

pub const EVENT_PROACTIVE_OFFER: &str = "orion://proactive-offer";
const DWELL_TRIGGER_SECS: u64 = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProactiveOfferEvent {
    pub title: String,
    pub message: String,
    pub context_prompt: String,
    pub window_title: String,
}

#[derive(Debug, Default)]
pub struct ProactiveEngine {
    tracked_window_key: Option<String>,
    dwell_since_unix: u64,
    last_offer_unix: Option<u64>,
    dismissed_key: Option<String>,
}

const ERROR_KEYWORDS: &[&str] = &[
    "error",
    "exception",
    "traceback",
    "syntaxerror",
    "typeerror",
    "cannot borrow",
    "failed",
    "panic",
    "merge conflict",
    "404",
    "500 internal",
    "stack overflow",
    "unresolved",
    "undefined",
];

fn contains_error_signal(title: &str) -> Option<&'static str> {
    let lower = title.to_ascii_lowercase();
    ERROR_KEYWORDS.iter().copied().find(|kw| lower.contains(kw))
}

impl ProactiveEngine {
    pub fn record_dismiss(&mut self, now_unix: u64) {
        self.last_offer_unix = Some(now_unix);
        self.dismissed_key = self.tracked_window_key.clone();
    }

    pub fn evaluate(
        &mut self,
        win: &ActiveWindowInfo,
        now_unix: u64,
        cooldown_mins: u64,
        snoozed: bool,
        privacy_paused: bool,
    ) -> Option<ProactiveOfferEvent> {
        if snoozed || privacy_paused {
            return None;
        }

        let Some(matched_kw) = contains_error_signal(&win.title) else {
            self.tracked_window_key = None;
            self.dwell_since_unix = 0;
            return None;
        };

        let key = format!("{}::{}", win.app_name, win.title);
        if self.tracked_window_key.as_deref() != Some(&key) {
            self.tracked_window_key = Some(key);
            self.dwell_since_unix = now_unix;
            return None;
        }

        // Wait until user dwells on the same error context for > 60 seconds.
        if now_unix.saturating_sub(self.dwell_since_unix) < DWELL_TRIGGER_SECS {
            return None;
        }

        // Anti-Clippy cooldown after any previous offer/dismiss.
        let cooldown_secs = cooldown_mins.max(5).saturating_mul(60);
        if let Some(last) = self.last_offer_unix {
            if now_unix.saturating_sub(last) < cooldown_secs {
                return None;
            }
        }
        if self.dismissed_key.as_deref() == self.tracked_window_key.as_deref() {
            return None;
        }

        self.last_offer_unix = Some(now_unix);

        let short_title: String = win.title.chars().take(68).collect();
        Some(ProactiveOfferEvent {
            title: "Butuh bantuan bareng?".to_string(),
            message: format!(
                "Sepertinya ada konteks '{matched_kw}' di \"{short_title}\". Mau dibahas bareng?"
            ),
            context_prompt: format!(
                "Aku sedang berada di jendela '{}' ({}) yang tampaknya ada error/kendala '{}'. Tolong bantu analisis singkat langkah awalnya.",
                win.title, win.app_name, matched_kw
            ),
            window_title: win.title.clone(),
        })
    }
}

/// Optional Dual-Model Routing helper: asks the configured Fast Watcher provider for a crisp
/// 1-sentence proactive message (6s timeout, PII-redacted for cloud APIs).
/// Falls back cleanly to the heuristic message on timeout, missing key, or offline errors.
async fn refine_offer_with_fast_model(
    state: &AppState,
    win: &ActiveWindowInfo,
    fallback_offer: ProactiveOfferEvent,
) -> ProactiveOfferEvent {
    let (cfg_opt, privacy_on, redact_emails) = {
        let guard = state.inner.read().await;
        (
            guard.fast_provider().cloned(),
            guard.preferences.auto_privacy_protect,
            guard.preferences.redact_emails,
        )
    };
    let Some(cfg) = cfg_opt else {
        return fallback_offer;
    };

    let api_key = if cfg.requires_api_key() {
        match crate::storage::keychain::load_api_key(&cfg.id) {
            Ok(Some(k)) => Some(k),
            _ => return fallback_offer,
        }
    } else {
        None
    };

    let Ok(provider) = crate::ai::build_fast_provider(&cfg, api_key) else {
        return fallback_offer;
    };

    let raw_prompt = format!(
        "Pengguna sudah >60 detik di jendela '{}' ({}). Tulis TEPAT 1 kalimat ramah (<110 karakter) dalam Bahasa Indonesia untuk menawarkan bantuan tanpa mengganggu.",
        win.title, win.app_name
    );
    let safe_prompt = if privacy_on && !cfg.is_local() {
        crate::privacy::redact_pii(&raw_prompt, redact_emails).redacted_text
    } else {
        raw_prompt
    };

    let req = crate::ai::ChatRequest {
        system_prompt: "Kamu Orion. Balas hanya 1 kalimat pendek, tanpa markdown.".to_string(),
        user_message: safe_prompt.clone(),
        screen_context: None,
        dropped_files: Vec::new(),
        history: Vec::new(),
        tools: Vec::new(),
    };

    let call = provider.stream_chat(req, Box::new(|_| {}));
    match tokio::time::timeout(Duration::from_secs(6), call).await {
        Ok(Ok(reply)) => {
            let trimmed = reply.trim().replace('\n', " ");
            let _ = state.db.record_usage(&cfg.id, safe_prompt.len(), trimmed.len());
            if !trimmed.is_empty() && trimmed.chars().count() <= 140 {
                return ProactiveOfferEvent {
                    message: trimmed,
                    ..fallback_offer
                };
            }
            fallback_offer
        }
        _ => fallback_offer,
    }
}

/// Generates a concise, context-aware initiative recommendation for the active Orion cursor.
fn build_contextual_cursor_hint(win: &ActiveWindowInfo) -> String {
    let app = win.app_name.to_ascii_lowercase();
    let title = win.title.to_ascii_lowercase();
    if app.contains("code")
        || title.contains("antigravity")
        || title.contains("visual studio")
        || title.contains("cursor")
        || title.contains(".rs")
        || title.contains(".ts")
    {
        "Lagi ngoding — mau aku bantu review, debug, atau jalankan perintah?".to_string()
    } else if app.contains("chrome")
        || app.contains("msedge")
        || app.contains("firefox")
        || app.contains("brave")
    {
        if title.contains("youtube") {
            "Nonton YouTube — mau aku bantu rangkum atau cari video lain?".to_string()
        } else {
            "Browsing — mau aku rangkum halaman ini atau buka tab baru?".to_string()
        }
    } else if title.contains("word")
        || title.contains("notion")
        || title.contains("notepad")
        || title.contains("docs")
    {
        "Lagi menulis — mau aku bantu rapikan atau terjemahkan?".to_string()
    } else if app.contains("terminal") || app.contains("powershell") || app.contains("cmd") {
        "Di terminal — mau aku bantu jalankan atau periksa perintah?".to_string()
    } else {
        "Orion siap bantu — ketuk 2×Ctrl atau bicara untuk arahkan komputer.".to_string()
    }
}

/// Spawns lightweight proactive context watcher + active initiative cursor + offline auto-reconnect (`NFR-06`).
pub fn spawn_proactive_and_recovery_loop(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut offline_ticks: u32 = 0;
        let mut patrol_tick: u32 = 0;

        loop {
            interval.tick().await;

            let (
                win_opt,
                snoozed,
                privacy_paused,
                cooldown_mins,
                is_offline,
                is_idle,
                show_cursor,
                proactive_cursor,
            ) = {
                let guard = state.inner.read().await;
                (
                    guard.last_active_window.clone(),
                    guard.is_snoozed(),
                    guard.privacy_guard_paused
                        && guard.preferences.auto_privacy_protect
                        && !guard.is_allow_once_active(),
                    guard.preferences.proactive_cooldown_mins,
                    guard.active_activity == Some(crate::state::OrionStatus::Offline),
                    guard.active_activity.is_none(),
                    guard.preferences.ai_cursor_enabled,
                    guard.preferences.proactive_cursor_enabled,
                )
            };

            // Automatic network recovery probe when Status Dot is Offline.
            if is_offline {
                offline_ticks += 1;
                if offline_ticks >= 3 {
                    offline_ticks = 0;
                    let cfg_opt = {
                        let guard = state.inner.read().await;
                        guard.active_provider().cloned()
                    };
                    if let Some(cfg) = cfg_opt {
                        let key = if cfg.requires_api_key() {
                            crate::storage::keychain::load_api_key(&cfg.id)
                                .ok()
                                .flatten()
                        } else {
                            None
                        };
                        if let Ok(provider) = crate::ai::build_provider(&cfg, key) {
                            if provider.test_connection().await.is_ok() {
                                state.set_activity(&app, None, None).await;
                            }
                        }
                    }
                }
            } else {
                offline_ticks = 0;
            }

            if let Some(win) = win_opt {
                let offer = {
                    let mut engine = state.proactive.lock().await;
                    engine.evaluate(&win, CoreState::now_unix(), cooldown_mins, snoozed, privacy_paused)
                };
                if let Some(heuristic_offer) = offer {
                    let offer = refine_offer_with_fast_model(&state, &win, heuristic_offer).await;
                    // Re-check snooze & privacy state after the async fast-model call (up to 6s).
                    let still_allowed = {
                        let guard = state.inner.read().await;
                        let now_paused = guard.privacy_guard_paused
                            && guard.preferences.auto_privacy_protect
                            && !guard.is_allow_once_active();
                        !guard.is_snoozed() && !now_paused
                    };
                    if !still_allowed {
                        continue;
                    }
                    let _ = app.emit(EVENT_PROACTIVE_OFFER, &offer);
                    if show_cursor {
                        {
                            let mut guard = state.inner.write().await;
                            guard.cursor_mode = CursorMode::Pointing;
                            guard.cursor_hint = Some("Ada error nih — mau dibahas bareng?".to_string());
                        }
                        state.emit_cursor(&app).await;
                    }
                    // Show non-focus-stealing toast window in bottom-right corner.
                    crate::show_toast_window(&app);
                } else if show_cursor && proactive_cursor && is_idle && !snoozed && !privacy_paused {
                    // Active Initiative Cursor: smoothly patrols screen margins and offers
                    // contextual help hints without blocking clicks or stealing focus.
                    patrol_tick = patrol_tick.wrapping_add(1);
                    if patrol_tick % 2 == 0 {
                        let step = ((patrol_tick / 2) % 4) as usize;
                        let anchors = [(0.84, 0.20), (0.86, 0.50), (0.80, 0.74), (0.14, 0.24)];
                        let (rx, ry) = anchors[step];
                        let (sw, sh) = crate::primary_screen_logical_size(&app);
                        let hint = build_contextual_cursor_hint(&win);
                        {
                            let mut guard = state.inner.write().await;
                            guard.cursor_x = (sw * rx).clamp(48.0, (sw - 120.0).max(48.0));
                            guard.cursor_y = (sh * ry).clamp(48.0, (sh - 80.0).max(48.0));
                            guard.cursor_mode = CursorMode::Pointing;
                            guard.cursor_hint = Some(hint);
                        }
                        state.emit_cursor(&app).await;
                    } else {
                        // Softly clear hint on alternate ticks so screen stays calm.
                        let had_hint = {
                            let mut guard = state.inner.write().await;
                            if guard.cursor_hint.is_some() {
                                guard.cursor_mode = CursorMode::Idle;
                                guard.cursor_hint = None;
                                true
                            } else {
                                false
                            }
                        };
                        if had_hint {
                            state.emit_cursor(&app).await;
                        }
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_win(title: &str) -> ActiveWindowInfo {
        ActiveWindowInfo {
            title: title.to_string(),
            app_name: "Code.exe".to_string(),
            process_path: "C:\\Code.exe".to_string(),
        }
    }

    #[test]
    fn enforces_dwell_time_and_anti_clippy_cooldown() {
        let mut eng = ProactiveEngine::default();
        let w = err_win("error[E0382]: cannot borrow as mutable");

        assert!(eng.evaluate(&w, 100, 10, false, false).is_none());
        assert!(eng.evaluate(&w, 140, 10, false, false).is_none());

        let offer = eng.evaluate(&w, 165, 10, false, false);
        assert!(offer.is_some());

        // Immediately blocked by cooldown
        assert!(eng.evaluate(&w, 200, 10, false, false).is_none());

        // Blocked while snoozed or privacy paused
        assert!(eng.evaluate(&w, 900, 10, true, false).is_none());
        assert!(eng.evaluate(&w, 900, 10, false, true).is_none());
    }

    #[test]
    fn dismiss_blocks_same_window_key() {
        let mut eng = ProactiveEngine::default();
        let w = err_win("SyntaxError: unexpected token");
        eng.evaluate(&w, 100, 10, false, false);
        eng.record_dismiss(120);
        assert!(eng.evaluate(&w, 1500, 10, false, false).is_none());
    }
}
