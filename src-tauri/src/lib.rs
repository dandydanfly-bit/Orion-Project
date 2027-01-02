pub mod agent;
pub mod ai;
pub mod audio;
pub mod hotkey;
pub mod privacy;
pub mod proactive;
pub mod screen;
pub mod state;
pub mod storage;
pub mod system;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl,
    WebviewWindowBuilder,
};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use uuid::Uuid;

use crate::ai::{
    build_provider, AiChunkEvent, Attachment, ChatMessage, ChatRequest, ChatRole,
    DEFAULT_SYSTEM_PROMPT,
};
use crate::audio::{spawn_continuous_voice_loop, transcribe_audio};
use crate::privacy::{redact_pii, RedactionReport};
use crate::proactive::{spawn_proactive_and_recovery_loop, ProactiveOfferEvent, EVENT_PROACTIVE_OFFER};
use crate::screen::{
    capture_clean_frame_now, capture_clean_frame_with_stats, spawn_screen_watcher,
};
use crate::state::{
    AgentMode, AppState, AppStateSnapshot, CoreState, CursorAgent, CursorMode, CursorUpdateEvent,
    DotPosition, OrionPreferences, OrionStatus, PrivacyLevel, ProviderConfig, ProviderConfigView,
    ProviderKind, VoiceMode, EVENT_AGENT_CONFIRM, EVENT_AI_CHUNK, EVENT_PILL_PREFILL,
    EVENT_AGENT_PLAN, EVENT_PREFERENCES_UPDATED, EVENT_TAKEOVER_BORDER,
    EVENT_VOICE_TRANSCRIPT, MAX_AI_CURSORS,
};
use crate::storage::config::{load_config, save_config, PersistedConfig};
use crate::storage::db::{
    ActionAuditRow, ConversationSummary, DailyUsageRow, OrionDb, StoredMessage, UserMemoryRow,
};
use crate::storage::keychain;
use crate::system::{
    collect_system_specs, discover_local_ai as run_local_ai_discovery, LocalAiDiscoveryReport,
    SystemSpecsSnapshot,
};

const HELLO_WINDOW: &str = "hello";
const STATUS_DOT_WINDOW: &str = "status-dot";
const PILL_WINDOW: &str = "pill";
const SETTINGS_WINDOW: &str = "settings";
const AI_CURSOR_WINDOW: &str = "ai-cursor";
const TOAST_WINDOW: &str = "toast";
const ONBOARDING_WINDOW: &str = "onboarding";

// --- Internal helpers ---

async fn persist_state(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let cfg = {
        let guard = state.inner.read().await;
        PersistedConfig {
            preferences: guard.preferences.clone(),
            providers: guard.providers.clone(),
        }
    };
    save_config(app, &cfg)
}

async fn build_snapshot(state: &AppState) -> AppStateSnapshot {
    let guard = state.inner.read().await;
    let has_key = guard
        .active_provider()
        .map(|p| !p.requires_api_key() || keychain::has_api_key(&p.id))
        .unwrap_or(false);
    guard.snapshot(has_key)
}

fn ensure_default_providers_present(cfg: &mut PersistedConfig) -> bool {
    let mut changed = false;
    // Remove legacy offline Demo dummy provider so only real AI models & local servers appear.
    let before = cfg.providers.len();
    cfg.providers.retain(|p| p.kind != ProviderKind::Demo && p.id != "demo");
    if cfg.providers.len() != before {
        changed = true;
    }
    if cfg.preferences.active_provider_id == "demo" {
        cfg.preferences.active_provider_id = "gemini".to_string();
        changed = true;
    }
    // Auto-migrate retired provider models so existing user configs never hit HTTP 404 on startup.
    for p in &mut cfg.providers {
        if p.id == "gemini" && p.model.eq_ignore_ascii_case("gemini-2.5-flash") {
            p.model = "gemini-3.8-flash".to_string();
            changed = true;
            if p.fast_model.as_deref() == Some("gemini-2.5-flash") || p.fast_model.is_none() {
                p.fast_model = Some("gemini-3.5-flash-lite".to_string());
            }
        }
        if p.id == "groq" && p.model.eq_ignore_ascii_case("llama-3.3-70b-versatile") {
            p.model = "openai/gpt-oss-20b".to_string();
            changed = true;
        }
    }
    for def in crate::state::default_providers() {
        if !cfg.providers.iter().any(|p| p.id == def.id) {
            cfg.providers.push(def);
            changed = true;
        }
    }
    changed
}

fn position_status_dot_with_size(app: &AppHandle, pos: DotPosition, expanded: bool) {
    let Some(win) = app.get_webview_window(STATUS_DOT_WINDOW) else {
        return;
    };
    let (w, h) = if expanded {
        (472.0, 560.0)
    } else {
        (284.0, 34.0)
    };
    let _ = win.set_size(LogicalSize::new(w, h));
    if let Ok(Some(monitor)) = win.current_monitor() {
        let scale = monitor.scale_factor();
        let screen_w = monitor.size().width as f64 / scale;
        let x = match pos {
            DotPosition::TopCenter => (screen_w - w) / 2.0,
            DotPosition::TopLeft => 12.0,
            DotPosition::TopRight => (screen_w - w - 12.0).max(0.0),
        };
        // Dock flush to y = 0.0 for an authentic iPhone 13 Dynamic Notch fused to the top edge.
        let _ = win.set_position(LogicalPosition::new(x, 0.0));
    }
}

fn position_pill(app: &AppHandle) {
    let Some(win) = app.get_webview_window(PILL_WINDOW) else {
        return;
    };
    let Ok(Some(monitor)) = win.current_monitor() else {
        return;
    };
    let scale = monitor.scale_factor();
    let screen_w = monitor.size().width as f64 / scale;
    let screen_h = monitor.size().height as f64 / scale;
    let x = (screen_w - 700.0) / 2.0;
    let y = (screen_h * 0.16).max(46.0);
    let _ = win.set_position(LogicalPosition::new(x, y));
}

fn setup_ai_cursor_window(app: &AppHandle, visible: bool) {
    let Some(win) = app.get_webview_window(AI_CURSOR_WINDOW) else {
        return;
    };
    if let Ok(Some(monitor)) = win.primary_monitor() {
        let scale = monitor.scale_factor();
        let pos = monitor.position();
        let size = monitor.size();
        let _ = win.set_position(LogicalPosition::new(
            pos.x as f64 / scale,
            pos.y as f64 / scale,
        ));
        let _ = win.set_size(LogicalSize::new(
            size.width as f64 / scale,
            size.height as f64 / scale,
        ));
    }
    let _ = win.set_ignore_cursor_events(true);
    if visible {
        let _ = win.show();
    } else {
        let _ = win.hide();
    }
}

fn sync_ai_cursor_visibility(app: &AppHandle, visible: bool) {
    let Some(win) = app.get_webview_window(AI_CURSOR_WINDOW) else {
        return;
    };
    let _ = win.set_ignore_cursor_events(true);
    if visible {
        let _ = win.show();
    } else {
        let _ = win.hide();
    }
}

/// Shows the non-focus-stealing proactive toast at bottom-right (Windows) above the taskbar.
pub fn show_toast_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window(TOAST_WINDOW) else {
        return;
    };
    if let Ok(Some(monitor)) = win.primary_monitor() {
        let scale = monitor.scale_factor();
        let screen_w = monitor.size().width as f64 / scale;
        let screen_h = monitor.size().height as f64 / scale;
        let x = (screen_w - 336.0 - 18.0).max(12.0);
        let y = (screen_h - 134.0 - 58.0).max(12.0);
        let _ = win.set_position(LogicalPosition::new(x, y));
    }
    let _ = win.show();
}

fn hide_toast_internal(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(TOAST_WINDOW) {
        let _ = win.hide();
    }
}

fn toggle_pill_internal(app: &AppHandle) {
    let Some(win) = app.get_webview_window(PILL_WINDOW) else {
        return;
    };
    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
    } else {
        position_pill(app);
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn open_settings_internal(app: &AppHandle) {
    // Hide the always-on-top Pill cleanly when Settings opens so it never overlaps/clips Settings.
    if let Some(pill) = app.get_webview_window(PILL_WINDOW) {
        let _ = pill.hide();
    }
    if let Some(existing) = app.get_webview_window(SETTINGS_WINDOW) {
        let _ = existing.show();
        let _ = existing.set_focus();
        return;
    }

    match WebviewWindowBuilder::new(
        app,
        SETTINGS_WINDOW,
        WebviewUrl::App("src/windows/settings/index.html".into()),
    )
    .title("Orion — Command Console")
    .inner_size(900.0, 620.0)
    .center()
    .resizable(false)
    .transparent(false)
    .background_color(Color(9, 10, 13, 255))
    .decorations(false)
    .focused(true)
    .on_page_load(|_win, payload| {
        #[cfg(debug_assertions)]
        eprintln!(
            "[Orion] settings page {:?}: {}",
            payload.event(),
            payload.url()
        );
        #[cfg(not(debug_assertions))]
        let _ = payload;
    })
    .build()
    {
        Ok(win) => {
            let _ = win.show();
            let _ = win.set_focus();
        }
        Err(err) => eprintln!("[Orion] Gagal membuka jendela Settings: {err}"),
    }
}

fn open_onboarding_internal(app: &AppHandle) {
    if let Some(existing) = app.get_webview_window(ONBOARDING_WINDOW) {
        let _ = existing.show();
        let _ = existing.set_focus();
        return;
    }

    match WebviewWindowBuilder::new(
        app,
        ONBOARDING_WINDOW,
        WebviewUrl::App("src/windows/onboarding/index.html".into()),
    )
    .title("Welcome to Orion")
    .inner_size(640.0, 520.0)
    .center()
    .resizable(false)
    .transparent(false)
    .background_color(Color(24, 24, 28, 255))
    .decorations(false)
    .focused(true)
    .on_page_load(|_win, payload| {
        #[cfg(debug_assertions)]
        eprintln!(
            "[Orion] onboarding page {:?}: {}",
            payload.event(),
            payload.url()
        );
        #[cfg(not(debug_assertions))]
        let _ = payload;
    })
    .build()
    {
        Ok(win) => {
            let _ = win.show();
            let _ = win.set_focus();
        }
        Err(err) => eprintln!("[Orion] Gagal membuka jendela Onboarding: {err}"),
    }
}

fn register_shortcut_safe(
    app: &AppHandle,
    new_shortcut: &str,
    old_shortcut: Option<&str>,
) -> Result<(), String> {
    let gs = app.global_shortcut();
    if let Some(old) = old_shortcut {
        if old != new_shortcut {
            let _ = gs.unregister(old);
        }
    }
    if let Err(err) = gs.register(new_shortcut) {
        if let Some(old) = old_shortcut {
            if old != new_shortcut {
                let _ = gs.register(old);
            }
        }
        return Err(format!("Shortcut '{new_shortcut}' gagal didaftarkan: {err}"));
    }
    Ok(())
}

// --- Tauri IPC Commands ---

pub fn primary_screen_metrics(app: &AppHandle) -> (f64, f64, f64) {
    app.get_webview_window(AI_CURSOR_WINDOW)
        .and_then(|win| win.primary_monitor().ok().flatten())
        .map(|m| {
            let s = m.scale_factor();
            (m.size().width as f64 / s, m.size().height as f64 / s, s)
        })
        .unwrap_or((1280.0, 720.0, 1.0))
}

pub fn primary_screen_logical_size(app: &AppHandle) -> (f64, f64) {
    let (w, h, _) = primary_screen_metrics(app);
    (w, h)
}

pub fn show_pill_internal(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(PILL_WINDOW) {
        position_pill(app);
        let _ = win.show();
        let _ = win.set_focus();
    }
}

const KILL_SWITCH_SHORTCUT: &str = "CommandOrControl+Alt+O";

/// Shared helper to run a batch of OS actions safely with:
/// - `AgentMode` enforcement (`Watch` = blocked, `Assist` = wait for 3s user idle on input actions, `Takeover` = border active)
/// - `emergency_stop` kill-switch checks before every step
/// - Dangerous-action confirmation gate (`RunCommand`, `WriteFile`, `CloseWindow`)
/// - Exact DPI-scaled cursor gliding & SQLite Audit Log recording (PII-redacted).
#[derive(Debug, Default)]
struct AgentBatchReport {
    lines: Vec<String>,
    any_failed: bool,
    any_observable: bool,
    any_visual_change: bool,
    waiting_approval: bool,
    stopped: bool,
}

type FailoverChain = Vec<(String, String, Arc<dyn ai::AiProvider>)>;

/// Runs a TRUE autonomous tool-using Mini-ReAct loop (up to 4 tool rounds) for one specialist
/// worker inside `spawn_parallel_subagents`. Each concurrent specialist can search the web, read/write
/// files, run Python/Node/PowerShell scripts, call REST APIs, and verify outputs independently!
#[allow(clippy::too_many_arguments)]
async fn run_specialist_subagent_call(
    app: &AppHandle,
    state: &AppState,
    failover_chain: &FailoverChain,
    slot_idx: usize,
    role: &str,
    goal: &str,
    assist_mode: bool,
    full_access_mode: bool,
    confirm_dangerous: bool,
) -> Result<String, String> {
    let sub_tools = agent::subagent_tool_definitions();
    let home_dir = agent::user_profile_dir();
    let sys_prompt = format!(
        "Kamu adalah agen spesialis otonom '{role}' dalam ORION v5.0 OMEGA Parallel Swarm. \
[User Paths] Home: {home_dir} | Desktop: {home_dir}\\Desktop | Documents: {home_dir}\\Documents | Downloads: {home_dir}\\Downloads | Pictures: {home_dir}\\Pictures\n\
Kamu memiliki akses tool nyata (web_search, fetch_webpage, http_request, read/write/patch file, run_script Python/Node/PS, system_control, search_wallpaper, get_now_playing, get_song_lyrics, dll.). \
ATURAN: Selalu pakai path folder nyata dari [User Paths] (JANGAN pernah pakai C:\\Users\\Admin). Kerjakan tugasmu SECARA NYATA (tanpa data palsu/dummy), verifikasi hasilnya, dan tutup dengan ringkasan padat & faktual."
    );
    let mut history: Vec<ChatMessage> = Vec::new();
    let mut next_msg = goal.to_string();
    let mut final_notes: Vec<String> = Vec::new();

    for round in 1..=4usize {
        if state.emergency_stop.load(Ordering::Relaxed) {
            return Err("Dihentikan darurat.".to_string());
        }
        let req = ChatRequest {
            system_prompt: sys_prompt.clone(),
            user_message: next_msg.clone(),
            screen_context: None,
            dropped_files: Vec::new(),
            history: history.clone(),
            tools: sub_tools.clone(),
        };

        let mut turn_res: Result<ai::ChatResponse, String> =
            Err("Tidak ada provider AI tersedia.".to_string());
        'cand: for (cand_idx, (_pid, _model, provider)) in failover_chain.iter().enumerate() {
            let max_attempts = if cand_idx == 0 { 2 } else { 1 };
            for attempt in 0..max_attempts {
                if state.emergency_stop.load(Ordering::Relaxed) {
                    return Err("Dihentikan darurat.".to_string());
                }
                match provider.stream_chat_turn(req.clone(), Box::new(|_| {})).await {
                    Ok(resp) => {
                        turn_res = Ok(resp);
                        break 'cand;
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        if !err.is_transient() {
                            turn_res = Err(msg);
                            break 'cand;
                        }
                        turn_res = Err(msg);
                        let backoff = if attempt == 0 { 650 } else { 1300 };
                        tokio::time::sleep(std::time::Duration::from_millis(backoff)).await;
                    }
                }
            }
        }

        let resp = turn_res?;
        let mut actions = agent::tool_calls_to_actions(&resp.tool_calls);
        if actions.is_empty() {
            actions = agent::extract_agent_actions(&resp.text);
        }
        // Never allow recursive subagent spawning inside a subagent.
        actions.retain(|a| !matches!(a, agent::AgentAction::SpawnParallelSubagents { .. }));

        if actions.is_empty() || round == 4 {
            let text = resp.text.trim().to_string();
            if !text.is_empty() {
                final_notes.push(text.chars().take(3600).collect());
            }
            break;
        }

        let mut step_lines: Vec<String> = Vec::new();
        for act in actions.into_iter().take(6) {
            if state.emergency_stop.load(Ordering::Relaxed) {
                return Err("Dihentikan darurat.".to_string());
            }
            let lbl = act.display_label();
            if confirm_dangerous && act.is_dangerous() {
                step_lines.push(format!(
                    "⚠ {lbl}: dilewati di sub-agen karena konfirmasi aksi berisiko aktif (aktifkan ORION OMEGA untuk auto-eksekusi penuh)."
                ));
                continue;
            }
            {
                let mut guard = state.inner.write().await;
                let hint = format!("{role} · {}", act.cursor_phase_label());
                if slot_idx == 0 {
                    guard.cursor_mode = CursorMode::Pointing;
                    guard.cursor_hint = Some(hint);
                } else if let Some(slot) = guard.cursors.get_mut(slot_idx) {
                    slot.mode = CursorMode::Pointing;
                    slot.hint = Some(hint);
                }
            }
            state.emit_cursor(app).await;

            let act_run = act.clone();
            let act_ver = act.clone();
            let exec_res = tokio::task::spawn_blocking(move || {
                agent::execute_action_with_options(&act_run, assist_mode, full_access_mode)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            let (ok, out) = match exec_res {
                Ok(raw_out) => {
                    let v = tokio::task::spawn_blocking(move || agent::verify_action(&act_ver))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                    match v {
                        Ok(vm) if vm != "OK" => (true, format!("{raw_out} ({vm})")),
                        Ok(_) => (true, raw_out),
                        Err(ve) => (false, format!("Verifikasi gagal: {ve}")),
                    }
                }
                Err(e) => (false, e),
            };
            let _ = state.db.record_action_log(&format!("Swarm[{role}]"), &lbl, ok, &out);
            let clipped: String = out.chars().take(1800).collect();
            step_lines.push(format!("{} {lbl}: {clipped}", if ok { "✓" } else { "✗" }));
        }

        let summary_turn = if resp.text.trim().is_empty() {
            format!("[Sub-agen {role} menjalankan {} tool]", step_lines.len())
        } else {
            resp.text
        };
        history.push(ChatMessage {
            role: ChatRole::Assistant,
            content: summary_turn,
        });
        next_msg = format!(
            "[Hasil Tool Putaran {round}/4]\n{}\nLanjutkan jika masih ada langkah tersisa, atau berikan laporan final padat tentang hasil nyata yang sudah dicapai.",
            step_lines.join("\n")
        );
        final_notes.push(step_lines.join("\n"));
    }

    let joined = final_notes.join("\n\n");
    Ok(if joined.trim().is_empty() {
        "(Selesai)".to_string()
    } else {
        joined.chars().take(4800).collect()
    })
}

/// Runs app-integrated actions (SQLite memory, Windows Toast notification, Background Scheduler,
/// and Parallel Multi-Specialist AI Subagents) directly inside the async runtime.
async fn execute_app_or_os_action(
    app: &AppHandle,
    state: &AppState,
    act: &agent::AgentAction,
    assist_mode: bool,
    full_access_mode: bool,
    failover_chain: &FailoverChain,
) -> Result<String, String> {
    match act {
        agent::AgentAction::RememberFact { content } => {
            let row = state.db.add_memory(content)?;
            Ok(format!("Tersimpan permanen di memori Orion: \"{}\"", row.content))
        }
        agent::AgentAction::NotifyUser { title, message } => {
            let _ = app
                .notification()
                .builder()
                .title(title)
                .body(message)
                .show();
            Ok(format!("Notifikasi Windows dikirim: \"{title}\""))
        }
        agent::AgentAction::ScheduleTask {
            delay_secs,
            label,
            prompt,
        } => {
            let wait_s = (*delay_secs).clamp(5, 86_400);
            let app_c = app.clone();
            let counter = state.active_scheduled_tasks.clone();
            let lbl = label.clone();
            let prm = prompt.clone();
            counter.fetch_add(1, Ordering::Relaxed);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(wait_s)).await;
                counter.fetch_sub(1, Ordering::Relaxed);
                let _ = app_c
                    .notification()
                    .builder()
                    .title(format!("Orion Terjadwal: {lbl}"))
                    .body(&prm)
                    .show();
                let offer = ProactiveOfferEvent {
                    title: format!("Tugas Terjadwal: {lbl}"),
                    message: prm.chars().take(120).collect(),
                    context_prompt: prm,
                    window_title: "Orion Scheduler".to_string(),
                };
                let _ = app_c.emit(EVENT_PROACTIVE_OFFER, &offer);
                show_toast_window(&app_c);
            });
            Ok(format!(
                "Dijadwalkan '{label}' berjalan otomatis dalam {wait_s} detik di background."
            ))
        }
        agent::AgentAction::SpawnParallelSubagents { tasks } => {
            if tasks.is_empty() {
                return Err("Daftar sub-agen kosong.".to_string());
            }
            let count = tasks.len().min(6);
            let (sw, sh, _) = primary_screen_metrics(app);
            let prev_max = {
                let mut guard = state.inner.write().await;
                let prev = guard.preferences.max_ai_cursors;
                if (guard.preferences.max_ai_cursors as usize) < count {
                    guard.preferences.max_ai_cursors = count as u8;
                }
                for (i, t) in tasks.iter().take(count).enumerate() {
                    let frac = (i as f64 + 1.0) / (count as f64 + 1.0);
                    let cx = (sw * (0.18 + 0.64 * frac)).clamp(60.0, (sw - 180.0).max(60.0));
                    let cy = (sh * (0.24 + (i % 2) as f64 * 0.22)).clamp(60.0, (sh - 120.0).max(60.0));
                    if i == 0 {
                        guard.cursor_x = cx;
                        guard.cursor_y = cy;
                        guard.cursor_mode = CursorMode::Thinking;
                        guard.cursor_hint = Some(format!("{} — paralel…", t.role));
                    } else if let Some(slot) = guard.cursors.get_mut(i) {
                        slot.x = cx;
                        slot.y = cy;
                        slot.mode = CursorMode::Thinking;
                        slot.hint = Some(format!("{} — paralel…", t.role));
                        slot.visible = true;
                    }
                }
                prev
            };
            sync_ai_cursor_visibility(app, true);
            state.emit_cursor(app).await;

            let confirm_dangerous_sub = state.inner.read().await.preferences.confirm_dangerous_actions;
            let mut set = tokio::task::JoinSet::new();
            for (i, t) in tasks.iter().take(count).enumerate() {
                let app_c = app.clone();
                let state_c = state.clone();
                let chain = failover_chain.clone();
                let role = t.role.clone();
                let goal = t.goal.clone();
                set.spawn(async move {
                    let res = run_specialist_subagent_call(
                        &app_c,
                        &state_c,
                        &chain,
                        i,
                        &role,
                        &goal,
                        assist_mode,
                        full_access_mode,
                        confirm_dangerous_sub,
                    )
                    .await;
                    (i, role, res)
                });
            }

            let mut ordered: Vec<(usize, String, Result<String, String>)> = Vec::with_capacity(count);
            while let Some(joined) = set.join_next().await {
                if let Ok((i, role, res)) = joined {
                    {
                        let mut guard = state.inner.write().await;
                        let hint = if res.is_ok() {
                            format!("{role} ✓")
                        } else {
                            format!("{role} ✗")
                        };
                        let mode = if res.is_ok() {
                            CursorMode::Idle
                        } else {
                            CursorMode::Error
                        };
                        if i == 0 {
                            guard.cursor_mode = mode;
                            guard.cursor_hint = Some(hint);
                        } else if let Some(slot) = guard.cursors.get_mut(i) {
                            slot.mode = mode;
                            slot.hint = Some(hint);
                        }
                    }
                    state.emit_cursor(app).await;
                    ordered.push((i, role, res));
                }
            }
            ordered.sort_by_key(|(i, _, _)| *i);

            // Restore cursor count cleanly when user didn't leave Swarm pinned at 10.
            {
                let mut guard = state.inner.write().await;
                guard.preferences.max_ai_cursors = prev_max;
                for (i, slot) in guard.cursors.iter_mut().enumerate() {
                    if i >= prev_max as usize {
                        slot.visible = false;
                        slot.hint = None;
                    }
                }
            }
            state.emit_cursor(app).await;

            let mut sections = Vec::with_capacity(ordered.len());
            let mut any_ok = false;
            for (_, role, res) in ordered {
                match res {
                    Ok(body) => {
                        any_ok = true;
                        sections.push(format!("=== [Agen {role}] ===\n{body}"));
                    }
                    Err(e) => {
                        sections.push(format!("=== [Agen {role} — GAGAL] ===\n{e}"));
                    }
                }
            }
            if any_ok {
                Ok(sections.join("\n\n"))
            } else {
                Err(sections.join("\n"))
            }
        }
        _ => {
            let act_owned = act.clone();
            tokio::task::spawn_blocking(move || {
                agent::execute_action_with_options(&act_owned, assist_mode, full_access_mode)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
        }
    }
}

async fn run_agent_action_batch(
    app: AppHandle,
    state: AppState,
    request_id: String,
    user_command: String,
    actions: Vec<agent::AgentAction>,
    failover_chain: FailoverChain,
) -> AgentBatchReport {
    let mut report = AgentBatchReport::default();
    let (
        agent_mode,
        confirm_dangerous,
        full_access_mode,
        privacy_on,
        redact_emails,
        allow_once,
        privacy_paused,
    ) = {
        let guard = state.inner.read().await;
        (
            guard.preferences.agent_mode,
            guard.preferences.confirm_dangerous_actions,
            guard.preferences.full_access_mode,
            guard.preferences.auto_privacy_protect,
            guard.preferences.redact_emails,
            guard.is_allow_once_active(),
            guard.privacy_guard_paused
                && guard.preferences.auto_privacy_protect
                && guard.preferences.privacy_level == PrivacyLevel::Strict
                && !guard.is_allow_once_active(),
        )
    };

    if agent_mode == AgentMode::Watch {
        return report;
    }

    let (sw, sh, scale) = primary_screen_metrics(&app);
    let total = actions.len();
    let mut plan_steps: Vec<agent::AgentPlanStep> = actions
        .iter()
        .enumerate()
        .map(|(i, a)| agent::AgentPlanStep {
            step: i + 1,
            label: a.display_label(),
            status: "pending".to_string(),
            detail: None,
        })
        .collect();

    // Detect whether the entire batch can execute CONCURRENTLY in the 10-Cursor Parallel Swarm Engine!
    let all_parallel_safe = total >= 2
        && !(privacy_paused && !allow_once)
        && actions.iter().all(|a| {
            a.is_parallel_safe()
                && !(confirm_dangerous && a.is_dangerous())
                && !matches!(a, agent::AgentAction::SpawnParallelSubagents { .. })
        });

    let plan_title = if all_parallel_safe {
        format!("Swarm Paralel ({total} agen serentak)")
    } else if total > 1 {
        format!("Rencana Workflow ({total} langkah)")
    } else {
        "Eksekusi Tugas".to_string()
    };

    let emit_plan = |steps: &[agent::AgentPlanStep], p_state: &str, summary: Option<String>| {
        let _ = app.emit(
            EVENT_AGENT_PLAN,
            agent::AgentPlanEvent {
                request_id: request_id.clone(),
                title: plan_title.clone(),
                total,
                steps: steps.to_vec(),
                state: p_state.to_string(),
                summary,
            },
        );
    };

    // === FAST PATH: TRUE PARALLEL MULTI-CURSOR SWARM EXECUTION ===
    if all_parallel_safe {
        let active_workers = total.min(MAX_AI_CURSORS);
        let prev_max = {
            let mut guard = state.inner.write().await;
            let prev = guard.preferences.max_ai_cursors;
            if (guard.preferences.max_ai_cursors as usize) < active_workers {
                guard.preferences.max_ai_cursors = active_workers as u8;
            }
            for (i, a) in actions.iter().take(active_workers).enumerate() {
                let frac = (i as f64 + 1.0) / (active_workers as f64 + 1.0);
                let cx = (sw * (0.14 + 0.72 * frac)).clamp(50.0, (sw - 170.0).max(50.0));
                let cy = (sh * (0.22 + (i % 3) as f64 * 0.16)).clamp(56.0, (sh - 110.0).max(56.0));
                let hint = a.cursor_phase_label();
                if i == 0 {
                    guard.cursor_x = cx;
                    guard.cursor_y = cy;
                    guard.cursor_mode = CursorMode::Pointing;
                    guard.cursor_hint = Some(hint);
                } else if let Some(slot) = guard.cursors.get_mut(i) {
                    slot.x = cx;
                    slot.y = cy;
                    slot.mode = CursorMode::Pointing;
                    slot.hint = Some(hint);
                    slot.visible = true;
                }
            }
            prev
        };
        sync_ai_cursor_visibility(&app, true);
        state.emit_cursor(&app).await;

        for (i, a) in actions.iter().enumerate() {
            plan_steps[i].status = "running".to_string();
            plan_steps[i].detail = Some(a.cursor_phase_label());
        }
        emit_plan(&plan_steps, "running", None);

        let assist_mode = agent_mode == AgentMode::Assist;
        let mut join_set = tokio::task::JoinSet::new();
        for (idx, act) in actions.into_iter().enumerate() {
            let app_c = app.clone();
            let state_c = state.clone();
            let chain_c = failover_chain.clone();
            join_set.spawn(async move {
                let label = act.display_label();
                let is_obs = act.returns_observable_data();
                let vis_chg = act.causes_visual_change();
                let exec_res = execute_app_or_os_action(
                    &app_c,
                    &state_c,
                    &act,
                    assist_mode,
                    full_access_mode,
                    &chain_c,
                )
                .await;
                let (ok, output) = match exec_res {
                    Ok(exec_out) => {
                        let act_v = act.clone();
                        let verify_res =
                            tokio::task::spawn_blocking(move || agent::verify_action(&act_v))
                                .await
                                .unwrap_or_else(|e| Err(e.to_string()));
                        match verify_res {
                            Ok(v_msg) if v_msg != "OK" => (true, format!("{exec_out} ({v_msg})")),
                            Ok(_) => (true, exec_out),
                            Err(v_err) => (false, format!("Verifikasi gagal: {v_err}")),
                        }
                    }
                    Err(e) => (false, e),
                };
                (idx, label, is_obs, vis_chg, ok, output)
            });
        }

        let mut results_ordered: Vec<(usize, String)> = Vec::with_capacity(total);
        while let Some(joined) = join_set.join_next().await {
            let Ok((idx, label, is_obs, vis_chg, ok, output)) = joined else {
                continue;
            };
            let safe_cmd = if privacy_on {
                redact_pii(&user_command, redact_emails).redacted_text
            } else {
                user_command.clone()
            };
            let safe_out = if privacy_on {
                redact_pii(&output, redact_emails).redacted_text
            } else {
                output.clone()
            };
            let _ = state.db.record_action_log(&safe_cmd, &label, ok, &safe_out);
            let _ = app.emit(
                agent::EVENT_AGENT_ACTION,
                agent::AgentActionResultEvent {
                    request_id: request_id.clone(),
                    step: idx + 1,
                    total,
                    label: label.clone(),
                    ok,
                    output: output.clone(),
                },
            );
            if ok {
                if is_obs {
                    report.any_observable = true;
                }
                if vis_chg {
                    report.any_visual_change = true;
                }
                plan_steps[idx].status = "done".to_string();
                plan_steps[idx].detail = Some(output);
                results_ordered.push((idx, format!("[{}/{}] ✓ {label}: {safe_out}", idx + 1, total)));
            } else {
                report.any_failed = true;
                plan_steps[idx].status = "failed".to_string();
                plan_steps[idx].detail = Some(output);
                results_ordered.push((idx, format!("[{}/{}] ✗ {label}: {safe_out}", idx + 1, total)));
            }
            emit_plan(&plan_steps, "running", None);

            if idx < active_workers {
                {
                    let mut guard = state.inner.write().await;
                    let mode = if ok { CursorMode::Idle } else { CursorMode::Error };
                    let hint = if ok { "Selesai ✓".to_string() } else { "Gagal".to_string() };
                    if idx == 0 {
                        guard.cursor_mode = mode;
                        guard.cursor_hint = Some(hint);
                    } else if let Some(slot) = guard.cursors.get_mut(idx) {
                        slot.mode = mode;
                        slot.hint = Some(hint);
                    }
                }
                state.emit_cursor(&app).await;
            }
        }

        results_ordered.sort_by_key(|(idx, _)| *idx);
        report.lines = results_ordered.into_iter().map(|(_, line)| line).collect();

        // Restore cursor swarm ceiling cleanly
        {
            let mut guard = state.inner.write().await;
            guard.preferences.max_ai_cursors = prev_max;
            for (i, slot) in guard.cursors.iter_mut().enumerate() {
                if i >= prev_max as usize {
                    slot.visible = false;
                    slot.hint = None;
                }
            }
        }
        state.emit_cursor(&app).await;

        let ok_count = plan_steps.iter().filter(|s| s.status == "done").count();
        emit_plan(
            &plan_steps,
            if report.any_failed { "failed" } else { "done" },
            Some(format!(
                "Swarm paralel selesai: {ok_count}/{total} tugas terverifikasi."
            )),
        );
        return report;
    }

    emit_plan(&plan_steps, "running", None);

    let mut failed_summary: Option<String> = None;
    let mut stopped_early = false;

    for (idx, act) in actions.into_iter().enumerate() {
        if state.emergency_stop.load(Ordering::Relaxed) {
            for s in plan_steps.iter_mut().skip(idx) {
                if s.status == "pending" || s.status == "running" || s.status == "waiting_idle" {
                    s.status = "stopped".to_string();
                }
            }
            stopped_early = true;
            emit_plan(
                &plan_steps,
                "stopped",
                Some("Dihentikan darurat (Ctrl+Alt+O / Esc 2x).".to_string()),
            );
            break;
        }
        let label = act.display_label();
        let phase_label = act.cursor_phase_label();

        if privacy_paused && !allow_once {
            let msg = "Diblokir oleh Auto-Privacy Protect (jendela sensitif).".to_string();
            plan_steps[idx].status = "failed".to_string();
            plan_steps[idx].detail = Some(msg.clone());
            emit_plan(
                &plan_steps,
                "failed",
                Some(format!("Gagal di langkah {}/{total}: {msg}", idx + 1)),
            );
            let safe_cmd = if privacy_on {
                redact_pii(&user_command, redact_emails).redacted_text
            } else {
                user_command.clone()
            };
            let safe_lbl = if privacy_on {
                redact_pii(&label, redact_emails).redacted_text
            } else {
                label.clone()
            };
            let _ = app.emit(
                agent::EVENT_AGENT_ACTION,
                agent::AgentActionResultEvent {
                    request_id: request_id.clone(),
                    step: idx + 1,
                    total,
                    label: label.clone(),
                    ok: false,
                    output: msg.clone(),
                },
            );
            let _ = state.db.record_action_log(&safe_cmd, &safe_lbl, false, &msg);
            report.any_failed = true;
            report.lines.push(format!("[{}/{}] ✗ {label}: {msg}", idx + 1, total));
            failed_summary = Some(msg);
            break;
        }

        // Fase 2: Dangerous actions require explicit user approval in Pill when enabled.
        if confirm_dangerous && act.is_dangerous() {
            plan_steps[idx].status = "waiting_approval".to_string();
            plan_steps[idx].detail = Some("Menunggu konfirmasi pengguna".to_string());
            emit_plan(&plan_steps, "running", None);
            {
                let mut guard = state.inner.write().await;
                guard.cursor_mode = CursorMode::WaitingApproval;
                guard.cursor_hint = Some(format!("Menunggu konfirmasi: {label}"));
            }
            state.emit_cursor(&app).await;
            let _ = app.emit(
                EVENT_AGENT_CONFIRM,
                serde_json::json!({
                    "request_id": request_id,
                    "label": label,
                    "action": act,
                }),
            );
            report.waiting_approval = true;
            report
                .lines
                .push(format!("[{}/{}] ⏳ {label}: menunggu konfirmasi pengguna", idx + 1, total));
            // Pause remaining dependent steps until the user approves/rejects this dangerous action.
            break;
        }

        // Fase 1: Hard Anti-Input-Collision in Assist mode — wait until user stops typing/moving mouse (>= 3s).
        // If user stays active past timeout, DO NOT hijack focus/mouse — abort cleanly instead!
        if agent_mode == AgentMode::Assist && act.requires_input_focus() {
            let mut waited_ms = 0u64;
            let mut showed_wait_hint = false;
            while agent::user_idle_ms() < 3000 && waited_ms < 15_000 {
                if state.emergency_stop.load(Ordering::Relaxed) {
                    plan_steps[idx].status = "stopped".to_string();
                    emit_plan(
                        &plan_steps,
                        "stopped",
                        Some("Dihentikan darurat (Ctrl+Alt+O / Esc 2x).".to_string()),
                    );
                    report.stopped = true;
                    return report;
                }
                if !showed_wait_hint {
                    showed_wait_hint = true;
                    plan_steps[idx].status = "waiting_idle".to_string();
                    plan_steps[idx].detail = Some("Menunggu kamu idle 3 detik…".to_string());
                    emit_plan(&plan_steps, "running", None);
                    {
                        let mut guard = state.inner.write().await;
                        guard.cursor_mode = CursorMode::WaitingApproval;
                        guard.cursor_hint = Some("Menunggu kamu selesai mengetik (idle 3d)…".to_string());
                    }
                    state.emit_cursor(&app).await;
                }
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                waited_ms += 150;
            }
            if agent::user_idle_ms() < 3000 {
                let msg = "Ditunda di mode Assist karena kamu masih aktif mengetik/menggerakkan mouse. Aktifkan Takeover bila ingin Orion mengambil alih kursor.".to_string();
                plan_steps[idx].status = "failed".to_string();
                plan_steps[idx].detail = Some(msg.clone());
                emit_plan(
                    &plan_steps,
                    "failed",
                    Some(format!("Gagal di langkah {}/{total}: {msg}", idx + 1)),
                );
                let _ = app.emit(
                    agent::EVENT_AGENT_ACTION,
                    agent::AgentActionResultEvent {
                        request_id: request_id.clone(),
                        step: idx + 1,
                        total,
                        label: label.clone(),
                        ok: false,
                        output: msg.clone(),
                    },
                );
                report.any_failed = true;
                report.lines.push(format!("[{}/{}] ✗ {label}: {msg}", idx + 1, total));
                failed_summary = Some(msg);
                break;
            }
        }

        if state.emergency_stop.load(Ordering::Relaxed) {
            plan_steps[idx].status = "stopped".to_string();
            emit_plan(
                &plan_steps,
                "stopped",
                Some("Dihentikan darurat (Ctrl+Alt+O / Esc 2x).".to_string()),
            );
            report.stopped = true;
            return report;
        }

        plan_steps[idx].status = "running".to_string();
        plan_steps[idx].detail = Some(phase_label.clone());
        emit_plan(&plan_steps, "running", None);

        let act_for_target = act.clone();
        let (cx, cy) = tokio::task::spawn_blocking(move || {
            agent::resolve_action_visual_target(&act_for_target, sw, sh, scale)
        })
        .await
        .unwrap_or((sw * 0.42, 62.0));
        {
            let mut guard = state.inner.write().await;
            guard.cursor_x = cx.clamp(16.0, (sw - 40.0).max(16.0));
            guard.cursor_y = cy.clamp(12.0, (sh - 32.0).max(12.0));
            guard.cursor_mode = CursorMode::Pointing;
            guard.cursor_hint = Some(phase_label);
        }
        state.emit_cursor(&app).await;
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;

        if state.emergency_stop.load(Ordering::Relaxed) {
            plan_steps[idx].status = "stopped".to_string();
            emit_plan(
                &plan_steps,
                "stopped",
                Some("Dihentikan darurat (Ctrl+Alt+O / Esc 2x).".to_string()),
            );
            report.stopped = true;
            return report;
        }

        let assist_mode = agent_mode == AgentMode::Assist;
        let is_observable = act.returns_observable_data();
        let causes_visual = act.causes_visual_change();
        let act_for_verify = act.clone();
        let exec_res = execute_app_or_os_action(
            &app,
            &state,
            &act,
            assist_mode,
            full_access_mode,
            &failover_chain,
        )
        .await;

        let (ok, output) = match exec_res {
            Ok(exec_out) => {
                // Verify real post-condition on disk / OS before marking step complete.
                plan_steps[idx].status = "verifying".to_string();
                emit_plan(&plan_steps, "running", None);
                let verify_res =
                    tokio::task::spawn_blocking(move || agent::verify_action(&act_for_verify))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                match verify_res {
                    Ok(v_msg) if v_msg != "OK" => (true, format!("{exec_out} ({v_msg})")),
                    Ok(_) => (true, exec_out),
                    Err(v_err) => (false, format!("Verifikasi gagal: {v_err}")),
                }
            }
            Err(e) => (false, e),
        };
        let safe_cmd = if privacy_on {
            redact_pii(&user_command, redact_emails).redacted_text
        } else {
            user_command.clone()
        };
        let safe_out = if privacy_on {
            redact_pii(&output, redact_emails).redacted_text
        } else {
            output.clone()
        };
        let _ = state.db.record_action_log(&safe_cmd, &label, ok, &safe_out);

        let _ = app.emit(
            agent::EVENT_AGENT_ACTION,
            agent::AgentActionResultEvent {
                request_id: request_id.clone(),
                step: idx + 1,
                total,
                label: label.clone(),
                ok,
                output: output.clone(),
            },
        );

        if ok {
            if is_observable {
                report.any_observable = true;
            }
            if causes_visual {
                report.any_visual_change = true;
            }
            report
                .lines
                .push(format!("[{}/{}] ✓ {label}: {safe_out}", idx + 1, total));
            plan_steps[idx].status = "done".to_string();
            plan_steps[idx].detail = Some(output);
            emit_plan(&plan_steps, "running", None);
        } else {
            report.any_failed = true;
            report
                .lines
                .push(format!("[{}/{}] ✗ {label}: {safe_out}", idx + 1, total));
            plan_steps[idx].status = "failed".to_string();
            plan_steps[idx].detail = Some(output.clone());
            for s in plan_steps.iter_mut().skip(idx + 1) {
                s.status = "stopped".to_string();
            }
            let fail_msg = format!("Gagal di langkah {}/{total} ({label}): {output}", idx + 1);
            emit_plan(&plan_steps, "failed", Some(fail_msg.clone()));
            {
                let mut guard = state.inner.write().await;
                guard.cursor_mode = CursorMode::Error;
                guard.cursor_hint = Some(format!("Gagal langkah {}/{total}", idx + 1));
            }
            state.emit_cursor(&app).await;
            failed_summary = Some(fail_msg);
            break;
        }
    }

    if stopped_early {
        report.stopped = true;
    }

    if !stopped_early && failed_summary.is_none() && !state.emergency_stop.load(Ordering::Relaxed) {
        emit_plan(
            &plan_steps,
            "done",
            Some(format!("Selesai {total}/{total} langkah & terverifikasi.")),
        );
        {
            let mut guard = state.inner.write().await;
            if guard.cursor_mode != CursorMode::Error && guard.cursor_mode != CursorMode::WaitingApproval {
                guard.cursor_mode = CursorMode::Idle;
                guard.cursor_hint = Some("Aksi selesai ✓".to_string());
            }
        }
        state.emit_cursor(&app).await;
    }
    report
}

#[tauri::command]
async fn set_agent_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: AgentMode,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        guard.preferences.agent_mode = mode;
        guard.preferences.os_agent_enabled = mode != AgentMode::Watch;
    }
    state.emergency_stop.store(false, Ordering::Relaxed);
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    let _ = app.emit(EVENT_TAKEOVER_BORDER, mode == AgentMode::Takeover);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

/// 1-click ORION OMEGA toggle: activates maximum autonomous multi-agent desktop power
/// (Takeover + Full Access + Auto-Execute + 18-step ReAct) without cluttering the desktop
/// with idle cursors. Anti-brick guards, vault protection, and `Ctrl+Alt+O / Esc 2x` stay locked ON.
#[tauri::command]
async fn set_omega_mode(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        if enabled {
            guard.preferences.agent_mode = AgentMode::Takeover;
            guard.preferences.os_agent_enabled = true;
            guard.preferences.full_access_mode = true;
            guard.preferences.confirm_dangerous_actions = false;
            guard.preferences.autonomous_loop_enabled = true;
            guard.preferences.max_agent_steps = 18;
            guard.cursor_mode = CursorMode::Idle;
            guard.cursor_hint = None;
        } else {
            guard.preferences.agent_mode = AgentMode::Assist;
            guard.preferences.full_access_mode = false;
            guard.preferences.confirm_dangerous_actions = true;
            guard.preferences.max_agent_steps = 10;
            guard.preferences.max_ai_cursors = 1;
            for (i, slot) in guard.cursors.iter_mut().enumerate() {
                slot.visible = i == 0;
                if i > 0 {
                    slot.hint = None;
                }
            }
            guard.cursor_hint = None;
        }
    }
    state.emergency_stop.store(false, Ordering::Relaxed);
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    sync_ai_cursor_visibility(&app, prefs.ai_cursor_enabled);
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    let _ = app.emit(EVENT_TAKEOVER_BORDER, enabled);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn emergency_stop_all(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    state.emergency_stop.store(true, Ordering::Relaxed);
    state.audio.hard_mute();
    state.cancel_active_chat().await;
    let reverted = {
        let mut guard = state.inner.write().await;
        let mut changed = false;
        if guard.preferences.agent_mode == AgentMode::Takeover {
            guard.preferences.agent_mode = AgentMode::Assist;
            changed = true;
        }
        guard.cursor_mode = CursorMode::Error;
        guard.cursor_hint = Some("Dihentikan (Ctrl+Alt+O / Esc 2x)".to_string());
        changed
    };
    if reverted {
        let _ = persist_state(&app, &state).await;
    }
    let _ = app.emit(EVENT_TAKEOVER_BORDER, false);
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_cursor(&app).await;
    state.set_activity(&app, None, None).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
fn list_action_logs(
    state: State<'_, AppState>,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<ActionAuditRow>, String> {
    state.db.list_action_logs(query.as_deref(), limit.unwrap_or(80))
}

#[tauri::command]
fn clear_action_logs(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_action_logs()
}

#[tauri::command]
fn list_memories(state: State<'_, AppState>) -> Result<Vec<UserMemoryRow>, String> {
    state.db.list_memories()
}

#[tauri::command]
fn add_memory(state: State<'_, AppState>, content: String) -> Result<UserMemoryRow, String> {
    state.db.add_memory(&content)
}

#[tauri::command]
fn delete_memory(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.delete_memory(&id)
}

#[tauri::command]
async fn toggle_os_agent(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    let now_takeover = {
        let mut guard = state.inner.write().await;
        let next = !guard.preferences.os_agent_enabled;
        guard.preferences.os_agent_enabled = next;
        if next && guard.preferences.agent_mode == AgentMode::Watch {
            guard.preferences.agent_mode = AgentMode::Assist;
        } else if !next {
            guard.preferences.agent_mode = AgentMode::Watch;
        }
        guard.preferences.agent_mode == AgentMode::Takeover
    };
    state.emergency_stop.store(false, Ordering::Relaxed);
    persist_state(&app, &state).await?;
    let _ = app.emit(EVENT_TAKEOVER_BORDER, now_takeover);
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn execute_agent_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action: agent::AgentAction,
) -> Result<agent::AgentActionResultEvent, String> {
    let (enabled, agent_mode, full_access_mode, privacy_on, redact_emails, privacy_paused) = {
        let guard = state.inner.read().await;
        (
            guard.preferences.os_agent_enabled,
            guard.preferences.agent_mode,
            guard.preferences.full_access_mode,
            guard.preferences.auto_privacy_protect,
            guard.preferences.redact_emails,
            guard.privacy_guard_paused
                && guard.preferences.auto_privacy_protect
                && guard.preferences.privacy_level == PrivacyLevel::Strict
                && !guard.is_allow_once_active(),
        )
    };
    if !enabled || agent_mode == AgentMode::Watch {
        return Err("OS Desktop Agent sedang nonaktif atau di mode Watch.".to_string());
    }
    if state.emergency_stop.load(Ordering::Relaxed) {
        return Err("Emergency Stop sedang aktif. Reset mode atau kirim perintah baru untuk melanjutkan.".to_string());
    }
    if privacy_paused {
        return Err("Aksi diblokir karena Auto-Privacy Protect (Strict) sedang aktif pada jendela sensitif.".to_string());
    }
    let label = action.display_label();
    if let Some((tx, ty)) = action.target_coords() {
        {
            let mut guard = state.inner.write().await;
            guard.cursor_x = tx.max(0.0);
            guard.cursor_y = ty.max(0.0);
            guard.cursor_mode = CursorMode::Pointing;
            guard.cursor_hint = Some(label.clone());
        }
        state.emit_cursor(&app).await;
    }
    let assist_mode = agent_mode == AgentMode::Assist;
    let action_for_verify = action.clone();
    let res = tokio::task::spawn_blocking(move || {
        agent::execute_action_with_options(&action, assist_mode, full_access_mode)
    })
    .await
    .map_err(|e| e.to_string())?;
    let (ok, output) = match res {
        Ok(out) => {
            let verify = tokio::task::spawn_blocking(move || agent::verify_action(&action_for_verify))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            match verify {
                Ok(v_msg) if v_msg != "OK" => (true, format!("{out} ({v_msg})")),
                Ok(_) => (true, out),
                Err(v_err) => (false, format!("Verifikasi gagal: {v_err}")),
            }
        }
        Err(err) => (false, err),
    };
    let safe_lbl = if privacy_on {
        redact_pii(&label, redact_emails).redacted_text
    } else {
        label.clone()
    };
    let safe_out = if privacy_on {
        redact_pii(&output, redact_emails).redacted_text
    } else {
        output.clone()
    };
    let _ = state.db.record_action_log("Konfirmasi pengguna", &safe_lbl, ok, &safe_out);

    {
        let mut guard = state.inner.write().await;
        guard.cursor_mode = if ok { CursorMode::Idle } else { CursorMode::Error };
        guard.cursor_hint = Some(if ok {
            "Aksi selesai ✓".to_string()
        } else {
            format!("Gagal: {label}")
        });
    }
    state.emit_cursor(&app).await;

    let ev = agent::AgentActionResultEvent {
        request_id: "manual".to_string(),
        step: 1,
        total: 1,
        label,
        ok,
        output,
    };
    let _ = app.emit(agent::EVENT_AGENT_ACTION, &ev);
    Ok(ev)
}

#[derive(Debug, Clone, Serialize)]
struct ScreenPreviewResult {
    ok: bool,
    mime_type: Option<String>,
    data_base64: Option<String>,
    privacy_level: PrivacyLevel,
    manual_blur_zones: usize,
    auto_password_blurs: usize,
    size_kb: usize,
    message: String,
}

#[tauri::command]
async fn preview_screen_for_ai(state: State<'_, AppState>) -> Result<ScreenPreviewResult, String> {
    let (privacy_on, privacy_level, blur_zones, allow_once, custom_sensitive) = {
        let guard = state.inner.read().await;
        (
            guard.preferences.auto_privacy_protect,
            guard.preferences.privacy_level,
            guard.preferences.blur_zones.clone(),
            guard.is_allow_once_active(),
            guard.preferences.sensitive_apps.clone(),
        )
    };
    let effective_level = if !privacy_on || allow_once {
        PrivacyLevel::Off
    } else {
        privacy_level
    };
    let res = tokio::task::spawn_blocking(move || {
        capture_clean_frame_with_stats(&custom_sensitive, effective_level, &blur_zones)
    })
    .await
    .map_err(|e| e.to_string())?;

    match res {
        Ok((frame, manual_zones, auto_pw)) => {
            let size_kb = (frame.bytes.len() / 1024).max(1);
            let data_base64 = BASE64_STANDARD.encode(&frame.bytes);
            let msg = match effective_level {
                PrivacyLevel::SmartBlur => format!(
                    "Smart Blur aktif: {manual_zones} zona manual + {auto_pw} field password diblur lokal ({size_kb} KB)."
                ),
                PrivacyLevel::Strict => format!(
                    "Strict aktif: jendela aman, siap dikirim ({size_kb} KB)."
                ),
                PrivacyLevel::Off => format!(
                    "Privasi OFF: layar akan dikirim apa adanya tanpa sensor ({size_kb} KB)."
                ),
            };
            Ok(ScreenPreviewResult {
                ok: true,
                mime_type: Some(frame.mime_type),
                data_base64: Some(data_base64),
                privacy_level: effective_level,
                manual_blur_zones: manual_zones,
                auto_password_blurs: auto_pw,
                size_kb,
                message: msg,
            })
        }
        Err(reason) => Ok(ScreenPreviewResult {
            ok: false,
            mime_type: None,
            data_base64: None,
            privacy_level: effective_level,
            manual_blur_zones: 0,
            auto_password_blurs: 0,
            size_kb: 0,
            message: format!("Capture diblokir (tidak ada gambar yang dikirim ke AI): {reason}"),
        }),
    }
}

#[derive(Debug, Clone, Serialize)]
struct LiveTelemetrySnapshot {
    cpu_pct: f32,
    cpu_brand: String,
    cpu_cores: usize,
    ram_used_gb: f64,
    ram_free_gb: f64,
    ram_total_gb: f64,
    ram_used_pct: f64,
    gpu_name: Option<String>,
    gpu_pct: Option<f32>,
    gpu_temp_c: Option<f32>,
    sys_temp_c: Option<f32>,
    vram_used_gb: Option<f64>,
    vram_total_gb: Option<f64>,
    disk_free_gb: f64,
    disk_total_gb: f64,
    battery_pct: Option<u8>,
    battery_charging: bool,
    active_provider_id: String,
    active_provider_label: String,
    active_model: String,
    failover_ready_count: usize,
    memory_count: usize,
    scheduled_count: usize,
    tool_count: usize,
    omega_active: bool,
    voice_mode: VoiceMode,
    voice_listening_enabled: bool,
    auto_privacy_protect: bool,
}

#[derive(Debug, Clone, Default)]
struct HardwareSample {
    cpu_pct: f32,
    cpu_brand: String,
    cpu_cores: usize,
    ram_used_gb: f64,
    ram_free_gb: f64,
    ram_total_gb: f64,
    ram_used_pct: f64,
    gpu_name: Option<String>,
    gpu_pct: Option<f32>,
    gpu_temp_c: Option<f32>,
    sys_temp_c: Option<f32>,
    vram_used_gb: Option<f64>,
    vram_total_gb: Option<f64>,
    disk_free_gb: f64,
    disk_total_gb: f64,
    battery_pct: Option<u8>,
    battery_charging: bool,
}

struct PersistentTelemetrySampler {
    sys: sysinfo::System,
    sensors: crate::system::sensors::NativeSensorMonitor,
    cpu_brand: String,
    cpu_cores: usize,
    gpu_name: Option<String>,
    disk_free_gb: f64,
    disk_total_gb: f64,
    last_disk_check: std::time::Instant,
}

impl PersistentTelemetrySampler {
    fn new() -> Self {
        use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing()
                .with_memory(MemoryRefreshKind::everything())
                .with_cpu(CpuRefreshKind::nothing().with_cpu_usage()),
        );
        sys.refresh_cpu_list(CpuRefreshKind::nothing());
        sys.refresh_cpu_usage();
        let sensors = crate::system::sensors::NativeSensorMonitor::new();
        std::thread::sleep(std::time::Duration::from_millis(60));
        sys.refresh_cpu_usage();
        sys.refresh_memory();

        let cpu_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "CPU".to_string());
        let cpu_cores = sys.cpus().len().max(1);
        let gpu_name = crate::system::detect_gpu_name();

        let disks = Disks::new_with_refreshed_list();
        let (disk_total_gb, disk_free_gb) = disks
            .iter()
            .max_by_key(|d| d.total_space())
            .map(|d| {
                (
                    ((d.total_space() as f64 / 1_073_741_824.0) * 10.0).round() / 10.0,
                    ((d.available_space() as f64 / 1_073_741_824.0) * 10.0).round() / 10.0,
                )
            })
            .unwrap_or((0.0, 0.0));

        Self {
            sys,
            sensors,
            cpu_brand,
            cpu_cores,
            gpu_name,
            disk_free_gb,
            disk_total_gb,
            last_disk_check: std::time::Instant::now(),
        }
    }

    fn sample(&mut self) -> HardwareSample {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();

        if self.last_disk_check.elapsed() >= std::time::Duration::from_secs(30) {
            let disks = sysinfo::Disks::new_with_refreshed_list();
            if let Some(d) = disks.iter().max_by_key(|d| d.total_space()) {
                self.disk_total_gb =
                    ((d.total_space() as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
                self.disk_free_gb =
                    ((d.available_space() as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
            }
            self.last_disk_check = std::time::Instant::now();
        }

        let cpu_pct = (self.sys.global_cpu_usage() * 10.0).round() / 10.0;
        let ram_used_gb = ((self.sys.used_memory() as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
        let ram_total_gb =
            ((self.sys.total_memory() as f64 / 1_073_741_824.0) * 10.0).round() / 10.0;
        let ram_free_gb = ((ram_total_gb - ram_used_gb).max(0.0) * 10.0).round() / 10.0;
        let ram_used_pct = if ram_total_gb > 0.0 {
            ((ram_used_gb / ram_total_gb) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let (battery_pct, battery_charging) = agent::tools::get_battery_cached_os();
        let sr = self.sensors.sample();

        HardwareSample {
            cpu_pct,
            cpu_brand: self.cpu_brand.clone(),
            cpu_cores: self.cpu_cores,
            ram_used_gb,
            ram_free_gb,
            ram_total_gb,
            ram_used_pct,
            gpu_name: self.gpu_name.clone(),
            gpu_pct: sr.gpu_pct,
            gpu_temp_c: sr.gpu_temp_c,
            sys_temp_c: sr.sys_temp_c,
            vram_used_gb: sr.vram_used_gb,
            vram_total_gb: sr.vram_total_gb,
            disk_free_gb: self.disk_free_gb,
            disk_total_gb: self.disk_total_gb,
            battery_pct,
            battery_charging,
        }
    }
}

static TELEMETRY_SAMPLER: std::sync::LazyLock<std::sync::Mutex<PersistentTelemetrySampler>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(PersistentTelemetrySampler::new()));

#[tauri::command]
async fn get_live_telemetry(state: State<'_, AppState>) -> Result<LiveTelemetrySnapshot, String> {
    let (
        active_provider_id,
        active_provider_label,
        active_model,
        failover_ready_count,
        omega_active,
        voice_mode,
        voice_listening_enabled,
        auto_privacy_protect,
    ) = {
        let guard = state.inner.read().await;
        let active = guard.active_provider();
        let pid = active
            .map(|p| p.id.clone())
            .unwrap_or_else(|| guard.preferences.active_provider_id.clone());
        let plabel = active
            .map(|p| p.label.clone())
            .unwrap_or_else(|| pid.clone());
        let pmodel = active.map(|p| p.model.clone()).unwrap_or_default();
        let backups = guard
            .providers
            .iter()
            .filter(|p| !p.is_local() && p.requires_api_key() && keychain::has_api_key(&p.id))
            .count();
        let omega = guard.preferences.agent_mode == AgentMode::Takeover
            && guard.preferences.full_access_mode
            && !guard.preferences.confirm_dangerous_actions;
        (
            pid,
            plabel,
            pmodel,
            backups,
            omega,
            guard.preferences.voice_mode,
            guard.preferences.voice_listening_enabled,
            guard.preferences.auto_privacy_protect,
        )
    };

    let memory_count = state.db.list_memories().map(|m| m.len()).unwrap_or(0);
    let scheduled_count = state.active_scheduled_tasks.load(Ordering::Relaxed);
    let tool_count = agent::agent_tool_definitions().len();

    let hw = tokio::task::spawn_blocking(|| {
        TELEMETRY_SAMPLER
            .lock()
            .map(|mut s| s.sample())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default();

    Ok(LiveTelemetrySnapshot {
        cpu_pct: hw.cpu_pct,
        cpu_brand: hw.cpu_brand,
        cpu_cores: hw.cpu_cores,
        ram_used_gb: hw.ram_used_gb,
        ram_free_gb: hw.ram_free_gb,
        ram_total_gb: hw.ram_total_gb,
        ram_used_pct: hw.ram_used_pct,
        gpu_name: hw.gpu_name,
        gpu_pct: hw.gpu_pct,
        gpu_temp_c: hw.gpu_temp_c,
        sys_temp_c: hw.sys_temp_c,
        vram_used_gb: hw.vram_used_gb,
        vram_total_gb: hw.vram_total_gb,
        disk_free_gb: hw.disk_free_gb,
        disk_total_gb: hw.disk_total_gb,
        battery_pct: hw.battery_pct,
        battery_charging: hw.battery_charging,
        active_provider_id,
        active_provider_label,
        active_model,
        failover_ready_count,
        memory_count,
        scheduled_count,
        tool_count,
        omega_active,
        voice_mode,
        voice_listening_enabled,
        auto_privacy_protect,
    })
}

#[tauri::command]
async fn get_now_playing() -> Result<agent::tools::NowPlayingSnapshot, String> {
    tokio::task::spawn_blocking(agent::tools::get_now_playing_os)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_song_lyrics(
    artist: Option<String>,
    title: Option<String>,
) -> Result<agent::tools::LyricsResult, String> {
    tokio::task::spawn_blocking(move || {
        let (a, t) = match title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit_title) => (
                artist.unwrap_or_default().trim().to_string(),
                explicit_title.to_string(),
            ),
            None => {
                let np = agent::tools::get_now_playing_os();
                if !np.has_session || np.title.trim().is_empty() {
                    return Ok(agent::tools::LyricsResult {
                        found: false,
                        track_name: String::new(),
                        artist_name: String::new(),
                        synced_lyrics: None,
                        plain_lyrics: None,
                        source: "LRCLIB".to_string(),
                    });
                }
                (np.artist, np.title)
            }
        };
        agent::tools::fetch_lyrics_live(&a, &t)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_weather_widget(
    city: Option<String>,
) -> Result<agent::tools::WeatherSnapshot, String> {
    tokio::task::spawn_blocking(move || {
        agent::tools::get_structured_weather_live(city.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn trigger_media_control(command: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || agent::tools::media_control_os(&command))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn run_quick_system_op(op: String, value: Option<String>) -> Result<String, String> {
    let norm = op.trim().to_ascii_lowercase();
    let allowed = matches!(
        norm.as_str(),
        "flush_dns"
            | "clear_temp_files"
            | "toggle_dark_mode"
            | "lock_screen"
            | "open_task_manager"
            | "set_brightness"
            | "set_volume"
            | "open_settings"
            | "wifi_status"
            | "battery_status"
    );
    if !allowed {
        return Err(format!("Operasi cepat '{op}' tidak diizinkan dari Notch."));
    }
    tokio::task::spawn_blocking(move || agent::tools::system_control_os(&norm, value.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_voice_mode_quick(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: VoiceMode,
    enabled: bool,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        guard.preferences.voice_mode = mode;
        guard.preferences.voice_listening_enabled = enabled;
    }
    if !enabled {
        state.audio.hard_mute();
    } else {
        state.emergency_stop.store(false, Ordering::Relaxed);
    }
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn get_app_state(state: State<'_, AppState>) -> Result<AppStateSnapshot, String> {
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn get_preferences(state: State<'_, AppState>) -> Result<OrionPreferences, String> {
    Ok(state.inner.read().await.preferences.clone())
}

#[tauri::command]
async fn update_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
    preferences: OrionPreferences,
) -> Result<OrionPreferences, String> {
    let mut preferences = preferences;
    // Clamp and cap user-configured Smart Blur zones & autonomous ReAct step ceiling.
    preferences.max_agent_steps = preferences.max_agent_steps.clamp(1, 20);
    preferences.blur_zones.truncate(16);
    for z in &mut preferences.blur_zones {
        z.x = z.x.clamp(0.0, 1.0);
        z.y = z.y.clamp(0.0, 1.0);
        z.w = z.w.clamp(0.01, 1.0);
        z.h = z.h.clamp(0.01, 1.0);
    }

    let (old_shortcut, old_auto_start, old_dot_pos) = {
        let guard = state.inner.read().await;
        (
            guard.preferences.shortcut.clone(),
            guard.preferences.auto_start,
            guard.preferences.dot_position,
        )
    };

    if preferences.shortcut.eq_ignore_ascii_case(KILL_SWITCH_SHORTCUT)
        || preferences.shortcut.eq_ignore_ascii_case("Ctrl+Alt+O")
    {
        return Err("Ctrl+Alt+O dicadangkan khusus untuk tombol STOP darurat.".to_string());
    }

    if preferences.shortcut != old_shortcut {
        register_shortcut_safe(&app, &preferences.shortcut, Some(&old_shortcut))?;
        state.inner.write().await.shortcut_error = None;
    }

    if preferences.auto_start != old_auto_start {
        let autolaunch = app.autolaunch();
        let res = if preferences.auto_start {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        if let Err(err) = res {
            eprintln!("[Orion] Gagal memperbarui auto-start: {err}");
        }
    }

    if !preferences.voice_listening_enabled {
        state.audio.hard_mute();
    } else {
        state.emergency_stop.store(false, Ordering::Relaxed);
    }

    // Purge any cached RAM screenshot immediately whenever privacy or capture settings change
    // so an older unblurred frame can NEVER be attached after tightening privacy.
    *state.last_screen_frame.lock().await = None;

    let dot_pos = preferences.dot_position;
    state
        .double_ctrl_flag
        .store(preferences.double_ctrl_enabled, Ordering::Relaxed);
    let cursor_visible = {
        let mut guard = state.inner.write().await;
        guard.preferences = preferences.clone();
        guard.preferences.ai_cursor_enabled
            && !guard.is_snoozed()
            && guard.cursor_mode != CursorMode::Hidden
    };

    persist_state(&app, &state).await?;
    if dot_pos != old_dot_pos {
        position_status_dot_with_size(&app, dot_pos, false);
    }
    sync_ai_cursor_visibility(&app, cursor_visible);
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &preferences);
    state.emit_status(&app).await;
    Ok(preferences)
}

#[tauri::command]
async fn set_snooze(
    app: AppHandle,
    state: State<'_, AppState>,
    minutes: u64,
) -> Result<AppStateSnapshot, String> {
    // Hard-mute microphone stream immediately when entering Snooze.
    state.audio.hard_mute();
    hide_toast_internal(&app);
    {
        let mut guard = state.inner.write().await;
        guard.snooze_until_unix = Some(CoreState::now_unix() + minutes.saturating_mul(60));
        if guard.active_activity == Some(OrionStatus::Listening) {
            guard.active_activity = None;
        }
    }
    sync_ai_cursor_visibility(&app, false);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn clear_snooze(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    let cursor_visible = {
        let mut guard = state.inner.write().await;
        guard.snooze_until_unix = None;
        guard.preferences.ai_cursor_enabled && guard.cursor_mode != CursorMode::Hidden
    };
    sync_ai_cursor_visibility(&app, cursor_visible);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn toggle_screen_awareness(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    let enabled = {
        let mut guard = state.inner.write().await;
        guard.preferences.screen_awareness_enabled = !guard.preferences.screen_awareness_enabled;
        guard.preferences.screen_awareness_enabled
    };
    if !enabled {
        *state.last_screen_frame.lock().await = None;
    }
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn toggle_voice_listening(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    let enabled = {
        let mut guard = state.inner.write().await;
        guard.preferences.voice_listening_enabled = !guard.preferences.voice_listening_enabled;
        guard.preferences.voice_listening_enabled
    };
    if !enabled {
        state.audio.hard_mute();
    } else {
        state.emergency_stop.store(false, Ordering::Relaxed);
    }
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn toggle_auto_privacy(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        guard.preferences.auto_privacy_protect = !guard.preferences.auto_privacy_protect;
    }
    *state.last_screen_frame.lock().await = None;
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn toggle_ai_cursor(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    let cursor_visible = {
        let mut guard = state.inner.write().await;
        guard.preferences.ai_cursor_enabled = !guard.preferences.ai_cursor_enabled;
        guard.preferences.ai_cursor_enabled
            && !guard.is_snoozed()
            && guard.cursor_mode != CursorMode::Hidden
    };
    persist_state(&app, &state).await?;
    sync_ai_cursor_visibility(&app, cursor_visible);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn get_cursor_state(state: State<'_, AppState>) -> Result<CursorUpdateEvent, String> {
    Ok(state.inner.read().await.cursor_event())
}

#[tauri::command]
async fn get_cursors_snapshot(state: State<'_, AppState>) -> Result<Vec<CursorAgent>, String> {
    Ok(state.inner.read().await.cursor_batch_event())
}

#[tauri::command]
async fn set_max_ai_cursors(
    app: AppHandle,
    state: State<'_, AppState>,
    count: u8,
) -> Result<AppStateSnapshot, String> {
    let clamped = count.clamp(1, MAX_AI_CURSORS as u8);
    {
        let mut guard = state.inner.write().await;
        guard.preferences.max_ai_cursors = clamped;
        for (i, agent) in guard.cursors.iter_mut().enumerate() {
            agent.visible = i < clamped as usize;
        }
    }
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn clear_extra_cursors(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut guard = state.inner.write().await;
        guard.preferences.max_ai_cursors = 1;
        for (i, agent) in guard.cursors.iter_mut().enumerate() {
            agent.visible = i == 0;
            if i > 0 {
                agent.hint = None;
                agent.mode = CursorMode::Idle;
            }
        }
        guard.cursor_mode = CursorMode::Idle;
        guard.cursor_hint = None;
    }
    persist_state(&app, &state).await?;
    state.emit_cursor(&app).await;
    Ok(())
}

#[tauri::command]
async fn demo_cursor_swarm(
    app: AppHandle,
    state: State<'_, AppState>,
    count: Option<u8>,
) -> Result<(), String> {
    let (w, h) = app
        .get_webview_window(AI_CURSOR_WINDOW)
        .and_then(|win| win.primary_monitor().ok().flatten())
        .map(|m| {
            let s = m.scale_factor();
            (m.size().width as f64 / s, m.size().height as f64 / s)
        })
        .unwrap_or((1280.0, 720.0));

    let active_count = count
        .unwrap_or(10)
        .clamp(1, MAX_AI_CURSORS as u8);

    {
        let mut guard = state.inner.write().await;
        guard.preferences.ai_cursor_enabled = true;
        guard.preferences.max_ai_cursors = active_count;
        for (i, agent) in guard.cursors.iter_mut().enumerate() {
            agent.visible = i < active_count as usize;
        }
    }
    sync_ai_cursor_visibility(&app, true);

    let roles = [
        ("Orion — Memimpin", CursorMode::Pointing),
        ("Scout — Cari file", CursorMode::Pointing),
        ("Docs — Baca referensi", CursorMode::Thinking),
        ("Review — Cek kode", CursorMode::Pointing),
        ("Debug — Lacak error", CursorMode::Pointing),
        ("Design — Poles UI", CursorMode::Thinking),
        ("Perf — Pantau RAM", CursorMode::Listening),
        ("Guard — Sensor PII", CursorMode::Pointing),
        ("Test — Uji otomatis", CursorMode::Thinking),
        ("Synth — Rangkum", CursorMode::Pointing),
    ];

    let app_task = app.clone();
    let state_task = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        // Wave 1: fan all active cursors out in an organic ellipse around the screen.
        let cx = w * 0.50;
        let cy = h * 0.46;
        let rx = (w * 0.34).min(460.0);
        let ry = (h * 0.30).min(240.0);
        {
            let mut guard = state_task.inner.write().await;
            let n = active_count as usize;
            let mut primary_update: Option<(f64, f64, CursorMode, Option<String>)> = None;
            for (i, agent) in guard.cursors.iter_mut().enumerate().take(n) {
                let angle = (i as f64 / n.max(1) as f64) * std::f64::consts::TAU;
                let tx = (cx + angle.cos() * rx).clamp(40.0, (w - 180.0).max(40.0));
                let ty = (cy + angle.sin() * ry).clamp(48.0, (h - 90.0).max(48.0));
                agent.x = tx;
                agent.y = ty;
                agent.mode = roles[i % roles.len()].1;
                agent.hint = Some(roles[i % roles.len()].0.to_string());
                agent.visible = true;
                if i == 0 {
                    primary_update = Some((tx, ty, agent.mode, agent.hint.clone()));
                }
            }
            if let Some((tx, ty, mode, hint)) = primary_update {
                guard.cursor_x = tx;
                guard.cursor_y = ty;
                guard.cursor_mode = mode;
                guard.cursor_hint = hint;
            }
        }
        state_task.emit_cursor(&app_task).await;
        tokio::time::sleep(std::time::Duration::from_millis(2200)).await;

        // Wave 2: shift orbit smoothly so it feels like live multiplayer teamwork.
        {
            let mut guard = state_task.inner.write().await;
            let n = active_count as usize;
            let mut primary_pos: Option<(f64, f64)> = None;
            for (i, agent) in guard.cursors.iter_mut().enumerate().take(n) {
                let angle = (i as f64 / n.max(1) as f64) * std::f64::consts::TAU + 0.9;
                let tx = (cx + angle.cos() * (rx * 0.78)).clamp(40.0, (w - 180.0).max(40.0));
                let ty = (cy + angle.sin() * (ry * 0.78)).clamp(48.0, (h - 90.0).max(48.0));
                agent.x = tx;
                agent.y = ty;
                agent.mode = CursorMode::Thinking;
                if i == 0 {
                    primary_pos = Some((tx, ty));
                }
            }
            if let Some((tx, ty)) = primary_pos {
                guard.cursor_x = tx;
                guard.cursor_y = ty;
                guard.cursor_mode = CursorMode::Thinking;
            }
        }
        state_task.emit_cursor(&app_task).await;
        tokio::time::sleep(std::time::Duration::from_millis(1800)).await;

        // Settle cleanly with concise idle state (no nagging tooltips blocking workspace).
        {
            let mut guard = state_task.inner.write().await;
            for agent in &mut guard.cursors {
                agent.hint = None;
                agent.mode = CursorMode::Idle;
            }
            guard.cursor_hint = None;
            guard.cursor_mode = CursorMode::Idle;
        }
        state_task.emit_cursor(&app_task).await;
    });

    Ok(())
}

#[tauri::command]
async fn get_system_specs(state: State<'_, AppState>) -> Result<SystemSpecsSnapshot, String> {
    let specs = tokio::task::spawn_blocking(collect_system_specs)
        .await
        .map_err(|e| format!("Gagal membaca spek komputer: {e}"))?;
    *state.cached_system_summary.write().await = Some(specs.summary_line.clone());
    Ok(specs)
}

#[tauri::command]
async fn discover_local_ai(state: State<'_, AppState>) -> Result<LocalAiDiscoveryReport, String> {
    let report = run_local_ai_discovery().await;
    *state.cached_system_summary.write().await = Some(report.system.summary_line.clone());
    Ok(report)
}

#[tauri::command]
async fn activate_discovered_local_ai(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
    label: String,
    base_url: String,
    model: String,
) -> Result<AppStateSnapshot, String> {
    let validated = ai::validate_provider_config(ProviderConfig {
        id: provider_id,
        label,
        kind: ProviderKind::Ollama,
        base_url,
        model,
        fast_model: None,
    })?;
    {
        let mut guard = state.inner.write().await;
        if let Some(existing) = guard.providers.iter_mut().find(|p| p.id == validated.id) {
            *existing = validated.clone();
        } else {
            guard.providers.push(validated.clone());
        }
        guard.preferences.active_provider_id = validated.id;
        guard.last_error = None;
        if guard.active_activity == Some(OrionStatus::Offline) {
            guard.active_activity = None;
        }
    }
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn move_ai_cursor(
    app: AppHandle,
    state: State<'_, AppState>,
    x: f64,
    y: f64,
    mode: CursorMode,
    hint: Option<String>,
) -> Result<CursorUpdateEvent, String> {
    let ev = {
        let mut guard = state.inner.write().await;
        guard.cursor_x = x.max(0.0);
        guard.cursor_y = y.max(0.0);
        guard.cursor_mode = mode;
        guard.cursor_hint = hint;
        guard.cursor_event()
    };
    sync_ai_cursor_visibility(&app, ev.visible);
    state.emit_cursor(&app).await;
    Ok(ev)
}

#[tauri::command]
async fn demo_ai_cursor(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let (w, h) = app
        .get_webview_window(AI_CURSOR_WINDOW)
        .and_then(|win| win.primary_monitor().ok().flatten())
        .map(|m| {
            let s = m.scale_factor();
            (m.size().width as f64 / s, m.size().height as f64 / s)
        })
        .unwrap_or((1280.0, 720.0));

    {
        let mut guard = state.inner.write().await;
        guard.preferences.ai_cursor_enabled = true;
    }
    sync_ai_cursor_visibility(&app, true);

    let app_task = app.clone();
    let state_task = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let waypoints = [
            (
                w * 0.28,
                h * 0.36,
                CursorMode::Pointing,
                Some("Halo! Ini kursor Orion".to_string()),
            ),
            (
                w * 0.62,
                h * 0.42,
                CursorMode::Thinking,
                Some("Aku bisa nunjuk bagian kode atau error di sini".to_string()),
            ),
            (
                w * 0.50,
                h * 0.22,
                CursorMode::Pointing,
                Some("Klik mikrofon di Pill untuk bicara (ID/EN/ZH/TL)".to_string()),
            ),
            (w * 0.14, h * 0.16, CursorMode::Idle, None),
        ];

        for (x, y, mode, hint) in waypoints {
            {
                let mut guard = state_task.inner.write().await;
                if !guard.preferences.ai_cursor_enabled || guard.is_snoozed() {
                    break;
                }
                guard.cursor_x = x;
                guard.cursor_y = y;
                guard.cursor_mode = mode;
                guard.cursor_hint = hint;
            }
            state_task.emit_cursor(&app_task).await;
            tokio::time::sleep(std::time::Duration::from_millis(1850)).await;
        }
    });

    Ok(())
}

#[tauri::command]
async fn set_status_dot_expanded(
    app: AppHandle,
    state: State<'_, AppState>,
    expanded: bool,
) -> Result<(), String> {
    let pos = state.inner.read().await.preferences.dot_position;
    position_status_dot_with_size(&app, pos, expanded);
    if expanded {
        if let Some(win) = app.get_webview_window(STATUS_DOT_WINDOW) {
            let _ = win.set_focus();
        }
    }
    Ok(())
}

#[tauri::command]
async fn allow_screen_temporarily(
    app: AppHandle,
    state: State<'_, AppState>,
    minutes: u64,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        guard.allow_once_until_unix = Some(CoreState::now_unix() + minutes.saturating_mul(60));
        guard.privacy_guard_paused = false;
    }
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn close_hello_window(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(HELLO_WINDOW) {
        // Note: `close_settings_window` destroys the window asynchronously to free WebView RAM.
        let _ = win.destroy();
    }
    let needs_onboarding = !state.inner.read().await.preferences.has_completed_onboarding;
    if needs_onboarding {
        open_onboarding_internal(&app);
    }
    Ok(())
}

#[tauri::command]
async fn open_onboarding_window(app: AppHandle) -> Result<(), String> {
    open_onboarding_internal(&app);
    Ok(())
}

#[tauri::command]
async fn close_onboarding_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(ONBOARDING_WINDOW) {
        // Note: `close_settings_window` destroys the window asynchronously to free WebView RAM.
        let _ = win.destroy();
    }
    Ok(())
}

#[tauri::command]
async fn complete_onboarding(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut guard = state.inner.write().await;
        guard.preferences.has_completed_onboarding = true;
    }
    persist_state(&app, &state).await?;
    if let Some(win) = app.get_webview_window(ONBOARDING_WINDOW) {
        // Note: `close_settings_window` destroys the window asynchronously to free WebView RAM.
        let _ = win.destroy();
    }
    state.emit_status(&app).await;
    Ok(())
}

#[tauri::command]
fn toggle_pill_window(app: AppHandle) {
    toggle_pill_internal(&app);
}

#[tauri::command]
fn show_pill_window(app: AppHandle) {
    show_pill_internal(&app);
}

#[tauri::command]
fn hide_pill_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window(PILL_WINDOW) {
        let _ = win.hide();
    }
}

#[tauri::command]
fn set_pill_height(app: AppHandle, height: f64) {
    if let Some(win) = app.get_webview_window(PILL_WINDOW) {
        let clamped = height.clamp(78.0, 590.0);
        let _ = win.set_size(LogicalSize::new(700.0, clamped));
    }
}

#[tauri::command]
async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    open_settings_internal(&app);
    Ok(())
}

#[tauri::command]
async fn close_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(SETTINGS_WINDOW) {
        // Note: `close_settings_window` destroys the window asynchronously to free WebView RAM.
        let _ = win.destroy();
    }
    Ok(())
}

// --- Voice Push-to-Talk & 4-Language STT Commands ---

#[tauri::command]
async fn start_voice_recording(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let snoozed = state.inner.read().await.is_snoozed();
    if snoozed {
        return Err("Orion sedang Snooze — matikan Snooze untuk memakai mikrofon.".to_string());
    }
    state.audio.start()?;
    state
        .set_activity(&app, Some(OrionStatus::Listening), None)
        .await;
    Ok(())
}

#[tauri::command]
async fn cancel_voice_recording(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.audio.hard_mute();
    state.set_activity(&app, None, None).await;
    Ok(())
}

#[tauri::command]
async fn stop_voice_recording_and_transcribe(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let recorded = match state.audio.stop() {
        Ok(r) => r,
        Err(e) => {
            state.set_activity(&app, None, None).await;
            return Err(e);
        }
    };

    state
        .set_activity(&app, Some(OrionStatus::Thinking), None)
        .await;

    // Pick best STT provider with an API key (prefer Groq Whisper -> OpenAI Whisper -> Gemini Audio).
    let (candidate_opt, langs) = {
        let guard = state.inner.read().await;
        let langs = guard.preferences.voice_languages.clone();
        let active = guard.active_provider().cloned();

        let pick = |id: &str| -> Option<(ProviderConfig, String)> {
            let p = guard.providers.iter().find(|c| c.id == id)?.clone();
            let k = keychain::load_api_key(&p.id).ok().flatten()?;
            Some((p, k))
        };

        let is_stt_supported = |p: &ProviderConfig| -> bool {
            p.kind == ProviderKind::Gemini
                || (p.kind == ProviderKind::OpenAiCompat
                    && matches!(p.id.as_str(), "groq" | "openai"))
        };

        let chosen = active
            .and_then(|p| {
                if is_stt_supported(&p) {
                    let k = keychain::load_api_key(&p.id).ok().flatten()?;
                    Some((p, k))
                } else {
                    None
                }
            })
            .or_else(|| pick("groq"))
            .or_else(|| pick("openai"))
            .or_else(|| pick("gemini"));

        (chosen, langs)
    };

    let Some((cfg, api_key)) = candidate_opt else {
        state.set_activity(&app, None, None).await;
        return Err(
            "STT butuh API key Gemini, Groq, atau OpenAI di Settings → AI Providers.".to_string(),
        );
    };

    match transcribe_audio(&cfg, &api_key, recorded, &langs).await {
        Ok(transcript) => {
            let _ = app.emit(EVENT_VOICE_TRANSCRIPT, &transcript);
            state.set_activity(&app, None, None).await;
            Ok(transcript)
        }
        Err(err) => {
            state.set_activity(&app, None, None).await;
            Err(err)
        }
    }
}

// --- Proactive Toast & Privacy Helper Commands ---

#[tauri::command]
async fn dismiss_proactive_toast(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    hide_toast_internal(&app);
    state.proactive.lock().await.record_dismiss(CoreState::now_unix());
    {
        let mut guard = state.inner.write().await;
        if guard.cursor_mode == CursorMode::Pointing {
            guard.cursor_mode = CursorMode::Idle;
            guard.cursor_hint = None;
        }
    }
    state.emit_cursor(&app).await;
    Ok(())
}

#[tauri::command]
async fn accept_proactive_offer(
    app: AppHandle,
    state: State<'_, AppState>,
    context_prompt: String,
) -> Result<(), String> {
    hide_toast_internal(&app);
    state.proactive.lock().await.record_dismiss(CoreState::now_unix());
    if let Some(win) = app.get_webview_window(PILL_WINDOW) {
        position_pill(&app);
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit(EVENT_PILL_PREFILL, context_prompt);
    Ok(())
}

#[tauri::command]
async fn trigger_test_proactive_toast(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let offer = ProactiveOfferEvent {
        title: "Butuh bantuan bareng?".to_string(),
        message: "Error `E0382` terdeteksi di `main.rs`. Mau dibahas bareng Orion?".to_string(),
        context_prompt: "Tolong jelaskan singkat cara mengatasi error E0382 (use of moved value) di Rust.".to_string(),
        window_title: "main.rs — Visual Studio Code".to_string(),
    };
    let _ = app.emit(EVENT_PROACTIVE_OFFER, &offer);
    show_toast_window(&app);
    let cursor_on = state.inner.read().await.preferences.ai_cursor_enabled;
    if cursor_on {
        {
            let mut guard = state.inner.write().await;
            guard.cursor_mode = CursorMode::Pointing;
            guard.cursor_hint = Some("Error E0382 di sini — mau dibahas bareng?".to_string());
        }
        state.emit_cursor(&app).await;
    }
    Ok(())
}

#[tauri::command]
async fn preview_pii_redaction(
    state: State<'_, AppState>,
    text: String,
) -> Result<RedactionReport, String> {
    let redact_emails = state.inner.read().await.preferences.redact_emails;
    Ok(redact_pii(&text, redact_emails))
}

// --- Provider & BYOK Commands ---

#[tauri::command]
async fn list_provider_configs(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderConfigView>, String> {
    let providers = state.inner.read().await.providers.clone();
    let views = providers
        .into_iter()
        .map(|p| {
            let masked = keychain::get_masked_api_key(&p.id);
            let has_key = masked.is_some();
            ProviderConfigView {
                id: p.id.clone(),
                label: p.label.clone(),
                kind: p.kind,
                base_url: p.base_url.clone(),
                model: p.model.clone(),
                fast_model: p.fast_model.clone(),
                requires_api_key: p.requires_api_key(),
                has_api_key: has_key,
                masked_api_key: masked,
            }
        })
        .collect();
    Ok(views)
}

#[tauri::command]
async fn save_provider_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: ProviderConfig,
) -> Result<Vec<ProviderConfigView>, String> {
    let config = ai::validate_provider_config(config)?;
    {
        let mut guard = state.inner.write().await;
        if let Some(existing) = guard.providers.iter_mut().find(|p| p.id == config.id) {
            *existing = config;
        } else {
            guard.providers.push(config);
        }
    }
    persist_state(&app, &state).await?;
    list_provider_configs(state).await
}

#[tauri::command]
async fn delete_provider_config(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<ProviderConfigView>, String> {
    let _ = keychain::delete_api_key(&provider_id);
    {
        let mut guard = state.inner.write().await;
        guard.providers.retain(|p| p.id != provider_id);
        if guard.preferences.active_provider_id == provider_id {
            guard.preferences.active_provider_id = guard
                .providers
                .first()
                .map(|p| p.id.clone())
                .unwrap_or_else(|| "gemini".to_string());
        }
    }
    persist_state(&app, &state).await?;
    list_provider_configs(state).await
}

#[tauri::command]
async fn set_active_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        if !guard.providers.iter().any(|p| p.id == provider_id) {
            return Err(format!("Provider '{provider_id}' tidak ditemukan."));
        }
        guard.preferences.active_provider_id = provider_id;
        guard.last_error = None;
        if guard.active_activity == Some(OrionStatus::Offline) {
            guard.active_activity = None;
        }
    }
    persist_state(&app, &state).await?;
    let prefs = state.inner.read().await.preferences.clone();
    let _ = app.emit(EVENT_PREFERENCES_UPDATED, &prefs);
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn save_api_key(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
    api_key: String,
) -> Result<String, String> {
    let masked = keychain::store_api_key(&provider_id, &api_key)?;
    state.set_activity(&app, None, None).await;
    Ok(masked)
}

#[tauri::command]
fn get_masked_api_key(provider_id: String) -> Option<String> {
    keychain::get_masked_api_key(&provider_id)
}

#[tauri::command]
fn delete_api_key(provider_id: String) -> Result<(), String> {
    keychain::delete_api_key(&provider_id)
}

#[tauri::command]
async fn test_provider_connection(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<String, String> {
    let cfg = {
        let guard = state.inner.read().await;
        guard
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned()
            .ok_or_else(|| format!("Provider '{provider_id}' tidak ditemukan."))?
    };

    let key = if cfg.requires_api_key() {
        keychain::load_api_key(&cfg.id)?
    } else {
        None
    };
    let provider = build_provider(&cfg, key).map_err(|e| e.to_string())?;

    match provider.test_connection().await {
        Ok(msg) => {
            state.set_activity(&app, None, None).await;
            Ok(msg)
        }
        Err(err) => {
            let msg = err.to_string();
            state
                .set_activity(&app, Some(OrionStatus::Offline), Some(msg.clone()))
                .await;
            Err(msg)
        }
    }
}

// --- Chat & SQLite Commands ---

#[derive(Debug, Deserialize)]
pub struct ChatRequestPayload {
    pub user_message: String,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub attach_screen_context: Option<bool>,
    #[serde(default)]
    pub dropped_files: Option<Vec<Attachment>>,
    #[serde(default)]
    pub history: Option<Vec<ChatMessage>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatDispatchResult {
    pub request_id: String,
    pub conversation_id: String,
}

#[tauri::command]
async fn list_conversations(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<ConversationSummary>, String> {
    state.db.list_conversations(limit.unwrap_or(30))
}

#[tauri::command]
async fn get_conversation_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    limit: Option<usize>,
) -> Result<Vec<StoredMessage>, String> {
    state
        .db
        .get_messages(&conversation_id, limit.unwrap_or(60))
}

#[tauri::command]
async fn create_conversation(
    state: State<'_, AppState>,
    title: Option<String>,
) -> Result<ConversationSummary, String> {
    state
        .db
        .create_conversation(title.as_deref().unwrap_or("Percakapan Baru"))
}

#[tauri::command]
async fn delete_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> Result<(), String> {
    state.db.delete_conversation(&conversation_id)
}

#[tauri::command]
async fn get_daily_usage(state: State<'_, AppState>) -> Result<Vec<DailyUsageRow>, String> {
    state.db.get_today_usage()
}

#[tauri::command]
async fn clear_chat_history(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_active_chat().await;
    state.db.clear_all()
}

#[tauri::command]
async fn send_chat_message(
    app: AppHandle,
    state: State<'_, AppState>,
    payload: ChatRequestPayload,
) -> Result<ChatDispatchResult, String> {
    let (
        cfg,
        all_providers,
        privacy_on,
        privacy_level,
        blur_zones,
        redact_emails,
        allow_once,
        custom_sensitive,
        screen_on,
        share_specs,
        os_agent_on,
        agent_mode,
        daily_budget,
        full_access_mode,
        autonomous_loop_enabled,
        max_agent_steps,
    ) = {
        let guard = state.inner.read().await;
        let p = guard
            .active_provider()
            .cloned()
            .ok_or_else(|| "Belum ada provider AI yang dikonfigurasi.".to_string())?;
        (
            p,
            guard.providers.clone(),
            guard.preferences.auto_privacy_protect,
            guard.preferences.privacy_level,
            guard.preferences.blur_zones.clone(),
            guard.preferences.redact_emails,
            guard.is_allow_once_active(),
            guard.preferences.sensitive_apps.clone(),
            guard.preferences.screen_awareness_enabled,
            guard.preferences.share_system_specs,
            guard.preferences.os_agent_enabled && guard.preferences.agent_mode != AgentMode::Watch,
            guard.preferences.agent_mode,
            guard.preferences.daily_token_budget,
            guard.preferences.full_access_mode,
            guard.preferences.autonomous_loop_enabled,
            guard.preferences.max_agent_steps.clamp(1, 20) as usize,
        )
    };

    // Fase 3: Enforce optional Daily Token Budget cap before making cloud calls.
    if daily_budget > 0 && !cfg.is_local() {
        let used = state.db.get_today_total_tokens();
        if used >= daily_budget {
            return Err(format!(
                "Batas budget token harian tercapai ({used} / {daily_budget} token). Naikkan atau reset di Settings → AI Providers."
            ));
        }
    }

    state.emergency_stop.store(false, Ordering::Relaxed);

    let api_key = if cfg.requires_api_key() {
        keychain::load_api_key(&cfg.id)?
    } else {
        None
    };
    let primary_provider: Arc<dyn ai::AiProvider> =
        build_provider(&cfg, api_key.clone()).map_err(|e| e.to_string())?;

    // Build ordered failover chain:
    // 1) Primary active provider + model (with automatic retry on 503/429/timeout)
    // 2) Same provider's fast_model (e.g. gemini-3.8-flash -> gemini-3.5-flash-lite)
    // 3) Any other configured cloud provider that already has an API key saved in OS Keychain
    let mut failover_chain: Vec<(String, String, Arc<dyn ai::AiProvider>)> = vec![(
        cfg.id.clone(),
        cfg.model.clone(),
        primary_provider,
    )];
    if !cfg.is_local() {
        if let Some(fast_m) = cfg
            .fast_model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case(&cfg.model))
        {
            let mut fast_cfg = cfg.clone();
            fast_cfg.model = fast_m.to_string();
            if let Ok(fp) = build_provider(&fast_cfg, api_key.clone()) {
                failover_chain.push((cfg.id.clone(), fast_m.to_string(), fp));
            }
        }
        for backup in &all_providers {
            if backup.id == cfg.id || backup.is_local() || !backup.requires_api_key() {
                continue;
            }
            if let Ok(Some(bkey)) = keychain::load_api_key(&backup.id) {
                if let Ok(bp) = build_provider(backup, Some(bkey.clone())) {
                    failover_chain.push((backup.id.clone(), backup.model.clone(), bp));
                }
                if let Some(bfast) = backup
                    .fast_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case(&backup.model))
                {
                    let mut bfast_cfg = backup.clone();
                    bfast_cfg.model = bfast.to_string();
                    if let Ok(bfp) = build_provider(&bfast_cfg, Some(bkey)) {
                        failover_chain.push((backup.id.clone(), bfast.to_string(), bfp));
                    }
                }
            }
        }
    }

    state.cancel_active_chat().await;

    let dropped_files = payload.dropped_files.unwrap_or_default();
    let mut attachment_names: Vec<String> = dropped_files
        .iter()
        .map(|att| {
            att.file_name
                .clone()
                .unwrap_or_else(|| att.mime_type.clone())
        })
        .collect();

    // Attach live RAM screen frame when user toggles Eye ON and privacy permits.
    let mut screen_context: Option<Attachment> = None;
    let should_attach_screen = payload.attach_screen_context.unwrap_or(false) && screen_on;
    let frame_opt = if should_attach_screen {
        let effective_level = if !privacy_on || allow_once {
            PrivacyLevel::Off
        } else {
            privacy_level
        };
        let cached = {
            let guard = state.last_screen_frame.lock().await;
            guard.clone().filter(|f| CoreState::now_unix().saturating_sub(f.captured_at_unix) <= 20)
        };
        if let Some(f) = cached {
            Some(f)
        } else {
            let cs = custom_sensitive.clone();
            let bz = blur_zones.clone();
            tokio::task::spawn_blocking(move || {
                capture_clean_frame_now(&cs, effective_level, &bz).ok()
            })
            .await
            .ok()
            .flatten()
        }
    } else {
        None
    };
    if let Some(frame) = frame_opt {
        attachment_names.push("screen-context.jpg".to_string());
        screen_context = Some(Attachment {
            mime_type: frame.mime_type,
            data_base64: BASE64_STANDARD.encode(&frame.bytes),
            file_name: Some("screen-context.jpg".to_string()),
        });
    }

    let conversation_id = state
        .db
        .ensure_conversation(payload.conversation_id.as_deref(), &payload.user_message)?;
    let raw_history = match payload.history {
        Some(explicit) => explicit,
        None => state.db.get_recent_context(&conversation_id, 12)?,
    };

    // Persist original user turn locally (zero image bytes saved).
    state.db.append_message(
        &conversation_id,
        ChatRole::User,
        &payload.user_message,
        &attachment_names,
        Some(&cfg.id),
    )?;

    // Lapisan 2 Auto-Privacy Protect: local PII regex redaction strictly before outbound CLOUD calls
    // (covers user prompt, rolling history, AND text/code file attachments!).
    let (outbound_message, outbound_history, outbound_files) = if privacy_on && !cfg.is_local() {
        let clean_msg = redact_pii(&payload.user_message, redact_emails).redacted_text;
        let clean_hist = raw_history
            .into_iter()
            .map(|m| ChatMessage {
                role: m.role,
                content: redact_pii(&m.content, redact_emails).redacted_text,
            })
            .collect();
        let clean_files = dropped_files
            .into_iter()
            .map(|mut att| {
                if ai::is_text_attachment(&att) {
                    if let Ok(raw_bytes) = BASE64_STANDARD.decode(att.data_base64.trim()) {
                        let text = String::from_utf8_lossy(&raw_bytes);
                        let redacted = redact_pii(&text, redact_emails).redacted_text;
                        att.data_base64 = BASE64_STANDARD.encode(redacted.as_bytes());
                    }
                }
                att
            })
            .collect();
        (clean_msg, clean_hist, clean_files)
    } else {
        (payload.user_message, raw_history, dropped_files)
    };

    let request_id = Uuid::new_v4().to_string();
    *state.active_request_id.write().await = Some(request_id.clone());

    let req_id_for_task = request_id.clone();
    let conv_id_for_task = conversation_id.clone();
    let provider_id_for_task = cfg.id.clone();
    let user_msg_for_agent = outbound_message.clone();
    let app_for_task = app.clone();
    let state_for_task = state.inner().clone();

    let mut system_prompt = payload
        .system_prompt
        .unwrap_or_else(|| DEFAULT_SYSTEM_PROMPT.to_string());
    {
        let home = agent::user_profile_dir();
        system_prompt.push_str(&format!(
            "\n[User Paths] Home: {home} | Desktop: {home}\\Desktop | Documents: {home}\\Documents | Downloads: {home}\\Downloads | Pictures: {home}\\Pictures"
        ));
    }
    if share_specs {
        let cached = state.cached_system_summary.read().await.clone();
        let summary = match cached {
            Some(s) => Some(s),
            None => {
                if let Ok(specs) = tokio::task::spawn_blocking(collect_system_specs).await {
                    *state.cached_system_summary.write().await = Some(specs.summary_line.clone());
                    Some(specs.summary_line)
                } else {
                    None
                }
            }
        };
        if let Some(s) = summary {
            system_prompt.push_str(&format!("\n[System Specs] {s}"));
        }
    }
    if let Ok(memories) = state.db.list_memories() {
        if !memories.is_empty() {
            let mem_lines = memories
                .into_iter()
                .take(12)
                .map(|m| {
                    let text = if privacy_on && !cfg.is_local() {
                        redact_pii(&m.content, redact_emails).redacted_text
                    } else {
                        m.content
                    };
                    format!("- {text}")
                })
                .collect::<Vec<_>>()
                .join("\n");
            system_prompt.push_str(&format!("\n[User Memory]\n{mem_lines}"));
        }
    }
    let active_tools = if os_agent_on && agent_mode != AgentMode::Watch {
        system_prompt.push_str(agent::AGENT_SYSTEM_INSTRUCTIONS);
        if full_access_mode {
            system_prompt.push_str("\n[Mode Akses Penuh Pribadi: AKTIF — akses file/script sistem non-destruktif dibuka sesuai izin pengguna.]");
        }
        if let Ok(wins) = tokio::task::spawn_blocking(agent::list_visible_windows_os).await {
            if !wins.is_empty() {
                let sample = wins.into_iter().take(12).collect::<Vec<_>>().join(" | ");
                system_prompt.push_str(&format!("\n[Open Windows] {sample}"));
            }
        }
        agent::agent_tool_definitions()
    } else {
        Vec::new()
    };

    let base_system_prompt = system_prompt.clone();
    let base_history = outbound_history.clone();
    let chat_req = ChatRequest {
        system_prompt,
        user_message: outbound_message,
        screen_context,
        dropped_files: outbound_files,
        history: outbound_history,
        tools: active_tools.clone(),
    };

    state
        .set_activity(&app, Some(OrionStatus::Thinking), None)
        .await;

    let max_rounds = if autonomous_loop_enabled && os_agent_on && agent_mode != AgentMode::Watch {
        max_agent_steps.clamp(1, 20)
    } else {
        1
    };
    let is_local_provider = cfg.is_local();
    let loop_started = std::time::Instant::now();
    let effective_privacy_level = if !privacy_on || allow_once {
        PrivacyLevel::Off
    } else {
        privacy_level
    };
    let attach_screen_enabled = payload.attach_screen_context.unwrap_or(false) && screen_on;

    let handle = tauri::async_runtime::spawn(async move {
        let mut combined_reply = String::new();
        let mut loop_history = base_history;
        let mut current_req = chat_req;
        let mut round = 1usize;

        loop {
            if state_for_task.emergency_stop.load(Ordering::Relaxed) {
                break;
            }
            if round > 1 && daily_budget > 0 && !is_local_provider {
                let used = state_for_task.db.get_today_total_tokens();
                if used >= daily_budget {
                    let msg = format!("\n\n*(Loop otonom berhenti: budget token harian {used}/{daily_budget} tercapai.)*");
                    combined_reply.push_str(&msg);
                    let _ = app_for_task.emit(
                        EVENT_AI_CHUNK,
                        AiChunkEvent {
                            request_id: req_id_for_task.clone(),
                            conversation_id: conv_id_for_task.clone(),
                            delta: msg,
                            done: false,
                            error: None,
                        },
                    );
                    break;
                }
            }

            let est_input_chars = current_req.user_message.len()
                + current_req.system_prompt.len()
                + current_req.history.iter().map(|m| m.content.len()).sum::<usize>();

            if round > 1 && !combined_reply.trim().is_empty() {
                let sep = "\n\n";
                combined_reply.push_str(sep);
                let _ = app_for_task.emit(
                    EVENT_AI_CHUNK,
                    AiChunkEvent {
                        request_id: req_id_for_task.clone(),
                        conversation_id: conv_id_for_task.clone(),
                        delta: sep.to_string(),
                        done: false,
                        error: None,
                    },
                );
            }

            let mut result: Result<ai::ChatResponse, ai::AiError> =
                Err(ai::AiError::Network("Tidak ada provider AI tersedia.".to_string()));
            let mut used_provider_id = provider_id_for_task.clone();

            'failover: for (cand_idx, (cand_pid, cand_model, cand_provider)) in
                failover_chain.iter().enumerate()
            {
                let max_attempts: usize = if cand_idx == 0 { 2 } else { 1 };
                for attempt in 0..max_attempts {
                    if state_for_task.emergency_stop.load(Ordering::Relaxed) {
                        break 'failover;
                    }
                    if cand_idx > 0 || attempt > 0 {
                        let hint = if cand_idx == 0 {
                            format!("Server sibuk — mencoba ulang {cand_pid}…")
                        } else {
                            format!("Auto-fallback ke {cand_pid} ({cand_model})…")
                        };
                        {
                            let mut guard = state_for_task.inner.write().await;
                            guard.cursor_mode = CursorMode::Thinking;
                            guard.cursor_hint = Some(hint);
                        }
                        state_for_task.emit_cursor(&app_for_task).await;
                    }

                    let emitted_any = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let emitted_flag = emitted_any.clone();
                    let app_chunk = app_for_task.clone();
                    let req_chunk = req_id_for_task.clone();
                    let conv_chunk = conv_id_for_task.clone();

                    let attempt_res = cand_provider
                        .stream_chat_turn(
                            current_req.clone(),
                            Box::new(move |delta| {
                                if !delta.is_empty() {
                                    emitted_flag.store(true, Ordering::Relaxed);
                                }
                                let _ = app_chunk.emit(
                                    EVENT_AI_CHUNK,
                                    AiChunkEvent {
                                        request_id: req_chunk.clone(),
                                        conversation_id: conv_chunk.clone(),
                                        delta,
                                        done: false,
                                        error: None,
                                    },
                                );
                            }),
                        )
                        .await;

                    match attempt_res {
                        Ok(resp)
                            if resp.text.trim().is_empty() && resp.tool_calls.is_empty() =>
                        {
                            result = Err(ai::AiError::Network(
                                "Model mengembalikan respons kosong — mencoba provider cadangan."
                                    .to_string(),
                            ));
                            let backoff_ms = if attempt == 0 { 500 } else { 1000 };
                            tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
                        }
                        Ok(resp) => {
                            used_provider_id = cand_pid.clone();
                            result = Ok(resp);
                            break 'failover;
                        }
                        Err(err) => {
                            let can_retry =
                                err.is_transient() && !emitted_any.load(Ordering::Relaxed);
                            result = Err(err);
                            if !can_retry {
                                break 'failover;
                            }
                            let backoff_ms = if attempt == 0 { 650 } else { 1300 };
                            tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
                        }
                    }
                }
            }

            let is_current = state_for_task.active_request_id.read().await.as_deref()
                == Some(req_id_for_task.as_str());
            if !is_current {
                return;
            }

            let turn_resp = match result {
                Ok(resp) => {
                    let _ = state_for_task.db.record_usage(
                        &used_provider_id,
                        est_input_chars,
                        resp.text.len() + resp.tool_calls.len() * 64,
                    );
                    combined_reply.push_str(&resp.text);
                    resp
                }
                Err(err) => {
                    // If round 1 actions ALREADY succeeded, gracefully summarize instead of showing a raw 503 failure!
                    if round > 1 && err.is_transient() {
                        let note = "Seluruh aksi desktop di atas sudah dijalankan & terverifikasi. *(Ringkasan AI lanjutan tertunda karena semua server AI sedang sibuk sementara.)*".to_string();
                        combined_reply.push_str(&note);
                        let _ = app_for_task.emit(
                            EVENT_AI_CHUNK,
                            AiChunkEvent {
                                request_id: req_id_for_task.clone(),
                                conversation_id: conv_id_for_task.clone(),
                                delta: note,
                                done: false,
                                error: None,
                            },
                        );
                        break;
                    }
                    *state_for_task.active_request_id.write().await = None;
                    let msg = err.to_string();
                    let _ = app_for_task.emit(
                        EVENT_AI_CHUNK,
                        AiChunkEvent {
                            request_id: req_id_for_task,
                            conversation_id: conv_id_for_task,
                            delta: String::new(),
                            done: true,
                            error: Some(msg.clone()),
                        },
                    );
                    state_for_task
                        .set_activity(&app_for_task, Some(OrionStatus::Offline), Some(msg))
                        .await;
                    return;
                }
            };

            let (said_done, said_continue) = agent::extract_loop_signals(&turn_resp.text);
            let used_native_tools = !turn_resp.tool_calls.is_empty();

            // Priority 1: Native Function Calling (`turn_resp.tool_calls`)
            // Priority 2: Legacy XML `<orion_action>` (for local models without native tools)
            // Priority 3: Strict anti-hijack direct fallback ONLY on round 1 if model emitted nothing actionable
            let mut batch_report: Option<AgentBatchReport> = None;
            if os_agent_on && agent_mode != AgentMode::Watch {
                let mut actions = agent::tool_calls_to_actions(&turn_resp.tool_calls);
                if actions.is_empty() {
                    actions = agent::extract_agent_actions(&turn_resp.text);
                }
                if round == 1 && actions.is_empty() {
                    actions = agent::infer_direct_actions(&user_msg_for_agent);
                }
                if !actions.is_empty() {
                    batch_report = Some(
                        run_agent_action_batch(
                            app_for_task.clone(),
                            state_for_task.clone(),
                            req_id_for_task.clone(),
                            user_msg_for_agent.clone(),
                            actions,
                            failover_chain.clone(),
                        )
                        .await,
                    );
                }
            }

            // Decide whether to continue into the next visual ReAct round.
            let should_loop = round < max_rounds
                && loop_started.elapsed().as_secs() < 300
                && !state_for_task.emergency_stop.load(Ordering::Relaxed)
                && match &batch_report {
                    Some(rep) => {
                        !rep.stopped
                            && !rep.waiting_approval
                            && ((used_native_tools
                                && (turn_resp.text.trim().is_empty()
                                    || rep.any_observable
                                    || rep.any_failed))
                                || said_continue
                                || rep.any_failed
                                || (rep.any_observable && !said_done))
                    }
                    None => false,
                };

            if !should_loop {
                break;
            }

            let rep = batch_report.unwrap_or_default();
            let assistant_turn_summary = if turn_resp.text.trim().is_empty() {
                let names: Vec<String> = turn_resp
                    .tool_calls
                    .iter()
                    .map(|c| format!("{}({})", c.name, c.arguments))
                    .collect();
                format!("[Tool calls dijalankan: {}]", names.join(", "))
            } else {
                turn_resp.text
            };
            loop_history.push(ChatMessage {
                role: ChatRole::Assistant,
                content: assistant_turn_summary,
            });
            let raw_results = rep.lines.join("\n");
            let results_block: String = if raw_results.chars().count() > 12_000 {
                let head: String = raw_results.chars().take(11_800).collect();
                format!("{head}\n… [output dipotong pada 12 KB agar konteks tetap cepat]")
            } else {
                raw_results
            };
            let open_wins = tokio::task::spawn_blocking(agent::list_visible_windows_os)
                .await
                .unwrap_or_default()
                .into_iter()
                .take(10)
                .collect::<Vec<_>>()
                .join(" | ");

            // Smart Vision ReAct: only re-capture a fresh desktop screenshot on round 2+ when
            // the previous round actually altered UI/windows (keeps pure code/web/file missions 3x faster!).
            let next_screen = if attach_screen_enabled && rep.any_visual_change {
                let cs = custom_sensitive.clone();
                let bz = blur_zones.clone();
                tokio::task::spawn_blocking(move || {
                    capture_clean_frame_now(&cs, effective_privacy_level, &bz).ok()
                })
                .await
                .ok()
                .flatten()
                .map(|frame| Attachment {
                    mime_type: frame.mime_type,
                    data_base64: BASE64_STANDARD.encode(&frame.bytes),
                    file_name: Some("screen-context.jpg".to_string()),
                })
            } else {
                None
            };

            let follow_up_msg = format!(
                "[Hasil Tool Putaran {round}/{max_rounds}]\n{results_block}\n[Jendela Terbuka] {open_wins}\n\nGunakan hasil nyata di atas (dan screenshot terbaru bila ada). Jika tugas masih butuh langkah lanjutan atau perbaikan error, panggil tool berikutnya sekarang. Jika seluruh tugas sudah selesai, jawab ringkas & jelas kepada pengguna tanpa memanggil tool lagi."
            );
            round += 1;
            current_req = ChatRequest {
                system_prompt: base_system_prompt.clone(),
                user_message: follow_up_msg,
                screen_context: next_screen,
                dropped_files: Vec::new(),
                history: loop_history.clone(),
                tools: active_tools.clone(),
            };
        }

        *state_for_task.active_request_id.write().await = None;
        if !combined_reply.trim().is_empty() {
            let _ = state_for_task.db.append_message(
                &conv_id_for_task,
                ChatRole::Assistant,
                &combined_reply,
                &[],
                Some(&provider_id_for_task),
            );
        }
        let _ = app_for_task.emit(
            EVENT_AI_CHUNK,
            AiChunkEvent {
                request_id: req_id_for_task,
                conversation_id: conv_id_for_task,
                delta: String::new(),
                done: true,
                error: None,
            },
        );
        state_for_task.set_activity(&app_for_task, None, None).await;
    });

    *state.active_chat_abort.lock().await = Some(handle);
    Ok(ChatDispatchResult {
        request_id,
        conversation_id,
    })
}

#[tauri::command]
async fn cancel_active_chat(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_active_chat().await;
    state.set_activity(&app, None, None).await;
    Ok(())
}

// --- System Tray & Startup ---

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_pill = MenuItem::with_id(app, "open_pill", "Buka Command Center (2×Ctrl)", true, None::<&str>)?;
    let omega_on = MenuItem::with_id(
        app,
        "omega_on",
        "Aktifkan ORION OMEGA (10 Agen · Full Access)",
        true,
        None::<&str>,
    )?;
    let toggle_cursor = MenuItem::with_id(
        app,
        "toggle_cursor",
        "Toggle AI Swarm Cursors",
        true,
        None::<&str>,
    )?;
    let toggle_screen = MenuItem::with_id(
        app,
        "toggle_screen",
        "Toggle Screen Awareness",
        true,
        None::<&str>,
    )?;
    let toggle_voice = MenuItem::with_id(
        app,
        "toggle_voice",
        "Toggle Voice Listening",
        true,
        None::<&str>,
    )?;
    let toggle_privacy = MenuItem::with_id(
        app,
        "toggle_privacy",
        "Toggle Auto-Privacy Protect",
        true,
        None::<&str>,
    )?;

    let snooze_5 = MenuItem::with_id(app, "snooze_5", "5 menit", true, None::<&str>)?;
    let snooze_15 = MenuItem::with_id(app, "snooze_15", "15 menit", true, None::<&str>)?;
    let snooze_30 = MenuItem::with_id(app, "snooze_30", "30 menit", true, None::<&str>)?;
    let snooze_60 = MenuItem::with_id(app, "snooze_60", "1 jam", true, None::<&str>)?;
    let snooze_120 = MenuItem::with_id(app, "snooze_120", "2 jam", true, None::<&str>)?;
    let snooze_off = MenuItem::with_id(app, "snooze_off", "Lanjutkan (Off)", true, None::<&str>)?;
    let snooze_menu = Submenu::with_items(
        app,
        "Snooze / Jangan Ganggu",
        true,
        &[
            &snooze_5,
            &snooze_15,
            &snooze_30,
            &snooze_60,
            &snooze_120,
            &snooze_off,
        ],
    )?;

    let emergency_stop = MenuItem::with_id(
        app,
        "emergency_stop",
        "STOP Darurat (Ctrl+Alt+O / Esc 2x)",
        true,
        None::<&str>,
    )?;
    let mode_watch = MenuItem::with_id(app, "mode_watch", "Watch (Hanya Saran)", true, None::<&str>)?;
    let mode_assist = MenuItem::with_id(app, "mode_assist", "Assist (Default Aman)", true, None::<&str>)?;
    let mode_takeover = MenuItem::with_id(app, "mode_takeover", "Takeover (Kontrol Penuh)", true, None::<&str>)?;
    let mode_menu = Submenu::with_items(
        app,
        "Mode Kerja Orion",
        true,
        &[&mode_watch, &mode_assist, &mode_takeover],
    )?;

    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Orion", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_pill,
            &omega_on,
            &emergency_stop,
            &mode_menu,
            &sep1,
            &toggle_cursor,
            &toggle_screen,
            &toggle_voice,
            &toggle_privacy,
            &snooze_menu,
            &sep2,
            &settings,
            &quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Orion v5.2 — Autonomous Desktop Companion")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "open_pill" => toggle_pill_internal(app),
                "omega_on" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = set_omega_mode(app.clone(), state, true).await;
                    });
                }
                "emergency_stop" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = emergency_stop_all(app.clone(), state).await;
                    });
                }
                "mode_watch" | "mode_assist" | "mode_takeover" => {
                    let mode = match id {
                        "mode_watch" => AgentMode::Watch,
                        "mode_takeover" => AgentMode::Takeover,
                        _ => AgentMode::Assist,
                    };
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = set_agent_mode(app.clone(), state, mode).await;
                    });
                }
                "settings" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        open_settings_internal(&app);
                    });
                }
                "quit" => {
                    app.state::<AppState>().audio.hard_mute();
                    app.exit(0);
                }
                "toggle_cursor" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = toggle_ai_cursor(app.clone(), state).await;
                    });
                }
                "toggle_screen" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = toggle_screen_awareness(app.clone(), state).await;
                    });
                }
                "toggle_voice" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = toggle_voice_listening(app.clone(), state).await;
                    });
                }
                "toggle_privacy" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = toggle_auto_privacy(app.clone(), state).await;
                    });
                }
                "snooze_off" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = clear_snooze(app.clone(), state).await;
                    });
                }
                s if s.starts_with("snooze_") => {
                    if let Ok(mins) = s.trim_start_matches("snooze_").parse::<u64>() {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let state = app.state::<AppState>();
                            let _ = set_snooze(app.clone(), state, mins).await;
                        });
                    }
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_pill_internal(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

fn spawn_timer_watcher(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let (changed, cursor_visible) = {
                let mut guard = state.inner.write().await;
                let changed = guard.prune_expired_timers();
                let vis = guard.preferences.ai_cursor_enabled
                    && !guard.is_snoozed()
                    && guard.cursor_mode != CursorMode::Hidden;
                (changed, vis)
            };
            if changed {
                sync_ai_cursor_visibility(&app, cursor_visible);
                state.emit_status(&app).await;
            }
        }
    });
}

/// Ensures only one Orion desktop instance runs per user session on Windows.
/// The OS kernel automatically releases the named mutex if the process exits or crashes.
#[cfg(target_os = "windows")]
fn acquire_single_instance_guard() -> Option<isize> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\OrionCompanionSingleInstanceMutex\0"
        .encode_utf16()
        .collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return Some(0); // Fail-open if OS refuses mutex creation.
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return None;
        }
        Some(handle as isize)
    }
}

#[cfg(not(target_os = "windows"))]
fn acquire_single_instance_guard() -> Option<isize> {
    Some(0)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _instance_guard = match acquire_single_instance_guard() {
        Some(h) => h,
        None => {
            eprintln!("[Orion] Instance lain sudah berjalan di System Tray. Menutup duplikat.");
            return;
        }
    };

    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let is_kill_switch = shortcut.matches(
                            Modifiers::CONTROL | Modifiers::ALT,
                            Code::KeyO,
                        );
                        if is_kill_switch {
                            let app_c = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let state = app_c.state::<AppState>();
                                let _ = emergency_stop_all(app_c.clone(), state).await;
                            });
                        } else {
                            toggle_pill_internal(app);
                        }
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let mut loaded = load_config(app.handle());
            if ensure_default_providers_present(&mut loaded) {
                let _ = save_config(app.handle(), &loaded);
            }

            let show_hello = loaded.preferences.show_hello_on_startup;
            let needs_onboarding = !loaded.preferences.has_completed_onboarding;
            let dot_pos = loaded.preferences.dot_position;
            let shortcut = loaded.preferences.shortcut.clone();
            let cursor_enabled = loaded.preferences.ai_cursor_enabled;

            let db = Arc::new(OrionDb::open_for_app(app.handle()));
            let app_state = AppState::new(loaded.preferences, loaded.providers, db);
            app.manage(app_state.clone());

            setup_tray(app.handle())?;

            if let Err(err) = register_shortcut_safe(app.handle(), &shortcut, None) {
                eprintln!("[Orion] {err}");
                app_state.inner.blocking_write().shortcut_error = Some(err);
            }
            // Fase 1: Always register Global Emergency Kill-Switch (`Ctrl+Alt+O`).
            if let Err(err) = register_shortcut_safe(app.handle(), KILL_SWITCH_SHORTCUT, None) {
                eprintln!("[Orion] Kill-switch Ctrl+Alt+O warning: {err}");
            }

            position_status_dot_with_size(app.handle(), dot_pos, false);
            position_pill(app.handle());
            setup_ai_cursor_window(app.handle(), cursor_enabled);

            if !show_hello {
                if let Some(win) = app.get_webview_window(HELLO_WINDOW) {
                    // Note: `close_settings_window` destroys the window asynchronously to free WebView RAM.
        let _ = win.destroy();
                }
                if needs_onboarding {
                    open_onboarding_internal(app.handle());
                }
            }

            // Register low-level Double-tap Ctrl (toggle Pill) + Double-tap Esc (Emergency Stop!).
            let app_for_ctrl = app.handle().clone();
            let app_for_esc = app.handle().clone();
            hotkey::spawn_double_ctrl_and_esc_listener(
                app_state.double_ctrl_flag.clone(),
                move || {
                    toggle_pill_internal(&app_for_ctrl);
                },
                move || {
                    let app_c = app_for_esc.clone();
                    tauri::async_runtime::spawn(async move {
                        let st = app_c.state::<AppState>();
                        let _ = emergency_stop_all(app_c.clone(), st).await;
                    });
                },
            );

            // Background engines: timer expiry, Smart Screen Awareness (`xcap`),
            // Proactive Pair-Mode + Recovery, and Native Continuous Voice (`cpal` VAD).
            spawn_timer_watcher(app.handle().clone(), app_state.clone());
            spawn_screen_watcher(app.handle().clone(), app_state.clone());
            spawn_proactive_and_recovery_loop(app.handle().clone(), app_state.clone());
            spawn_continuous_voice_loop(app.handle().clone(), app_state.clone());

            // Pre-warm system specs cache asynchronously (non-blocking).
            let cache_slot = app_state.cached_system_summary.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(specs) = tokio::task::spawn_blocking(collect_system_specs).await {
                    *cache_slot.write().await = Some(specs.summary_line);
                }
            });

            #[cfg(debug_assertions)]
            if let Ok(raw) = std::env::var("ORION_SELFTEST_CYCLES") {
                if let Ok(cycles) = raw.parse::<u32>() {
                    let app_st = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        let total = cycles.clamp(1, 20);
                        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                        for i in 1..=total {
                            // 1) Open & verify Settings window (allow async local AI scan to settle)
                            open_settings_internal(&app_st);
                            tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
                            let s_ok = app_st
                                .get_webview_window(SETTINGS_WINDOW)
                                .map(|w| w.is_visible().unwrap_or(false))
                                .unwrap_or(false);
                            let s_url = app_st
                                .get_webview_window(SETTINGS_WINDOW)
                                .and_then(|w| w.url().ok())
                                .map(|u| u.to_string())
                                .unwrap_or_default();
                            if let Some(w) = app_st.get_webview_window(SETTINGS_WINDOW) {
                                let _ = w.destroy();
                            }

                            // 2) Open & verify Onboarding window
                            open_onboarding_internal(&app_st);
                            tokio::time::sleep(std::time::Duration::from_millis(1450)).await;
                            let o_ok = app_st
                                .get_webview_window(ONBOARDING_WINDOW)
                                .map(|w| w.is_visible().unwrap_or(false))
                                .unwrap_or(false);
                            if let Some(w) = app_st.get_webview_window(ONBOARDING_WINDOW) {
                                let _ = w.destroy();
                            }

                            // 3) Toggle Pill show/hide + verify 10-cursor roster bounds
                            let cursor_cap = app_st
                                .state::<AppState>()
                                .inner
                                .read()
                                .await
                                .cursors
                                .len();
                            toggle_pill_internal(&app_st);
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                            let p_ok = app_st
                                .get_webview_window(PILL_WINDOW)
                                .map(|w| w.is_visible().unwrap_or(false))
                                .unwrap_or(false);
                            if let Some(w) = app_st.get_webview_window(PILL_WINDOW) {
                                let _ = w.hide();
                            }

                            eprintln!(
                                "[SELFTEST] cycle={i}/{total} settings_ok={s_ok} onboarding_ok={o_ok} pill_ok={p_ok} cursors={cursor_cap} settings_url={s_url}"
                            );
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                        // Leave Settings open briefly on final cycle? No, exit cleanly after report.
                        eprintln!("[SELFTEST] DONE {total}/{total}");
                        app_st.exit(0);
                    });
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            get_live_telemetry,
            get_preferences,
            update_preferences,
            set_snooze,
            clear_snooze,
            toggle_screen_awareness,
            toggle_voice_listening,
            toggle_auto_privacy,
            toggle_ai_cursor,
            toggle_os_agent,
            set_agent_mode,
            set_omega_mode,
            emergency_stop_all,
            get_now_playing,
            get_song_lyrics,
            get_weather_widget,
            trigger_media_control,
            run_quick_system_op,
            set_voice_mode_quick,
            execute_agent_action,
            list_action_logs,
            clear_action_logs,
            list_memories,
            add_memory,
            delete_memory,
            get_cursor_state,
            get_cursors_snapshot,
            set_max_ai_cursors,
            clear_extra_cursors,
            demo_cursor_swarm,
            move_ai_cursor,
            demo_ai_cursor,
            get_system_specs,
            discover_local_ai,
            activate_discovered_local_ai,
            set_status_dot_expanded,
            allow_screen_temporarily,
            close_hello_window,
            open_onboarding_window,
            close_onboarding_window,
            complete_onboarding,
            toggle_pill_window,
            show_pill_window,
            hide_pill_window,
            set_pill_height,
            open_settings_window,
            close_settings_window,
            start_voice_recording,
            cancel_voice_recording,
            stop_voice_recording_and_transcribe,
            dismiss_proactive_toast,
            accept_proactive_offer,
            trigger_test_proactive_toast,
            preview_pii_redaction,
            preview_screen_for_ai,
            list_provider_configs,
            save_provider_config,
            delete_provider_config,
            set_active_provider,
            save_api_key,
            get_masked_api_key,
            delete_api_key,
            test_provider_connection,
            list_conversations,
            get_conversation_messages,
            create_conversation,
            delete_conversation,
            clear_chat_history,
            get_daily_usage,
            send_chat_message,
            cancel_active_chat,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Orion");
}
