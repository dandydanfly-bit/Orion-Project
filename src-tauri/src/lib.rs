pub mod ai;
pub mod audio;
pub mod privacy;
pub mod proactive;
pub mod screen;
pub mod state;
pub mod storage;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl,
    WebviewWindowBuilder,
};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use uuid::Uuid;

use crate::ai::{
    build_provider, AiChunkEvent, Attachment, ChatMessage, ChatRequest, ChatRole,
    DEFAULT_SYSTEM_PROMPT,
};
use crate::state::{
    AppState, AppStateSnapshot, CoreState, CursorMode, CursorUpdateEvent, DotPosition,
    OrionPreferences, OrionStatus, ProviderConfig, ProviderConfigView, EVENT_AI_CHUNK,
    EVENT_PREFERENCES_UPDATED,
};
use crate::storage::config::{load_config, save_config, PersistedConfig};
use crate::storage::db::{ConversationSummary, OrionDb, StoredMessage};
use crate::storage::keychain;

const HELLO_WINDOW: &str = "hello";
const STATUS_DOT_WINDOW: &str = "status-dot";
const PILL_WINDOW: &str = "pill";
const SETTINGS_WINDOW: &str = "settings";
const AI_CURSOR_WINDOW: &str = "ai-cursor";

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

fn position_status_dot_with_size(app: &AppHandle, pos: DotPosition, expanded: bool) {
    let Some(win) = app.get_webview_window(STATUS_DOT_WINDOW) else {
        return;
    };
    let (w, h) = if expanded {
        (244.0, 326.0)
    } else {
        (44.0, 26.0)
    };
    let _ = win.set_size(LogicalSize::new(w, h));
    if let Ok(Some(monitor)) = win.current_monitor() {
        let scale = monitor.scale_factor();
        let screen_w = monitor.size().width as f64 / scale;
        let x = match pos {
            DotPosition::TopCenter => (screen_w - w) / 2.0,
            DotPosition::TopLeft => 10.0,
            DotPosition::TopRight => (screen_w - w - 10.0).max(0.0),
        };
        let _ = win.set_position(LogicalPosition::new(x, 6.0));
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
    let x = (screen_w - 580.0) / 2.0;
    let y = (screen_h * 0.20).max(48.0);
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
    // Critical: overlay must ALWAYS pass mouse clicks through to underlying apps.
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
    if let Some(existing) = app.get_webview_window(SETTINGS_WINDOW) {
        let _ = existing.show();
        let _ = existing.set_focus();
        return;
    }

    let _ = WebviewWindowBuilder::new(
        app,
        SETTINGS_WINDOW,
        WebviewUrl::App("src/windows/settings/index.html".into()),
    )
    .title("Orion — Settings")
    .inner_size(780.0, 540.0)
    .center()
    .resizable(false)
    .transparent(true)
    .decorations(false)
    .build();
}

fn register_shortcut_safe(app: &AppHandle, new_shortcut: &str, old_shortcut: Option<&str>) -> Result<(), String> {
    let gs = app.global_shortcut();
    if let Some(old) = old_shortcut {
        if old != new_shortcut {
            let _ = gs.unregister(old);
        }
    }
    if let Err(err) = gs.register(new_shortcut) {
        // Restore old shortcut if re-registering the new one failed.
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
    let (old_shortcut, old_auto_start) = {
        let guard = state.inner.read().await;
        (guard.preferences.shortcut.clone(), guard.preferences.auto_start)
    };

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

    let dot_pos = preferences.dot_position;
    let cursor_visible = {
        let mut guard = state.inner.write().await;
        guard.preferences = preferences.clone();
        guard.preferences.ai_cursor_enabled
            && !guard.is_snoozed()
            && guard.cursor_mode != CursorMode::Hidden
    };

    persist_state(&app, &state).await?;
    position_status_dot_with_size(&app, dot_pos, false);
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
    {
        let mut guard = state.inner.write().await;
        guard.snooze_until_unix = Some(CoreState::now_unix() + minutes.saturating_mul(60));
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
    {
        let mut guard = state.inner.write().await;
        guard.preferences.screen_awareness_enabled = !guard.preferences.screen_awareness_enabled;
    }
    persist_state(&app, &state).await?;
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
async fn toggle_voice_listening(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateSnapshot, String> {
    {
        let mut guard = state.inner.write().await;
        guard.preferences.voice_listening_enabled = !guard.preferences.voice_listening_enabled;
    }
    persist_state(&app, &state).await?;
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
    persist_state(&app, &state).await?;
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
                Some("Halo! Ini kursor Orion ✨".to_string()),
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
                Some("Tekan Alt + Space kapan aja untuk chat cepat".to_string()),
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
    }
    state.emit_status(&app).await;
    Ok(build_snapshot(&state).await)
}

#[tauri::command]
fn close_hello_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window(HELLO_WINDOW) {
        // Destroy (not hide) so WebView memory is returned to the OS immediately.
        let _ = win.destroy();
    }
}

#[tauri::command]
fn toggle_pill_window(app: AppHandle) {
    toggle_pill_internal(&app);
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
        let clamped = height.clamp(76.0, 560.0);
        let _ = win.set_size(LogicalSize::new(580.0, clamped));
    }
}

#[tauri::command]
fn open_settings_window(app: AppHandle) {
    open_settings_internal(&app);
}

#[tauri::command]
fn close_settings_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window(SETTINGS_WINDOW) {
        // Destroy on close to honor low-RAM lifecycle rules.
        let _ = win.destroy();
    }
}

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
                id: p.id,
                label: p.label,
                kind: p.kind,
                base_url: p.base_url,
                model: p.model,
                fast_model: p.fast_model,
                requires_api_key: p.kind != crate::state::ProviderKind::Ollama,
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
    let cfg = {
        let guard = state.inner.read().await;
        guard
            .active_provider()
            .cloned()
            .ok_or_else(|| "Belum ada provider AI yang dikonfigurasi.".to_string())?
    };

    let api_key = if cfg.requires_api_key() {
        keychain::load_api_key(&cfg.id)?
    } else {
        None
    };
    let provider = build_provider(&cfg, api_key).map_err(|e| e.to_string())?;

    // Cancel any previous in-flight generation cleanly.
    state.cancel_active_chat().await;

    let dropped_files = payload.dropped_files.unwrap_or_default();
    let attachment_names: Vec<String> = dropped_files
        .iter()
        .map(|att| {
            att.file_name
                .clone()
                .unwrap_or_else(|| att.mime_type.clone())
        })
        .collect();

    // Ensure SQLite conversation and load rolling context window (12 messages / ~6 turns)
    // BEFORE inserting the current user message so it isn't duplicated in history.
    let conversation_id = state
        .db
        .ensure_conversation(payload.conversation_id.as_deref(), &payload.user_message)?;
    let rolling_history = match payload.history {
        Some(explicit) => explicit,
        None => state.db.get_recent_context(&conversation_id, 12)?,
    };

    // Privacy: persist only message text & attachment filenames, never image bytes.
    state.db.append_message(
        &conversation_id,
        ChatRole::User,
        &payload.user_message,
        &attachment_names,
        Some(&cfg.id),
    )?;

    let request_id = Uuid::new_v4().to_string();
    *state.active_request_id.write().await = Some(request_id.clone());

    let req_id_for_task = request_id.clone();
    let conv_id_for_task = conversation_id.clone();
    let provider_id_for_task = cfg.id.clone();
    let app_for_task = app.clone();
    let state_for_task = state.inner().clone();

    let chat_req = ChatRequest {
        system_prompt: payload
            .system_prompt
            .unwrap_or_else(|| DEFAULT_SYSTEM_PROMPT.to_string()),
        user_message: payload.user_message,
        // Screen context attachment pipeline connects in Tahap 4.
        screen_context: None,
        dropped_files,
        history: rolling_history,
    };

    state
        .set_activity(&app, Some(OrionStatus::Thinking), None)
        .await;

    let handle = tauri::async_runtime::spawn(async move {
        let app_chunk = app_for_task.clone();
        let req_chunk = req_id_for_task.clone();
        let conv_chunk = conv_id_for_task.clone();
        let result = provider
            .stream_chat(
                chat_req,
                Box::new(move |delta| {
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

        // Guard against stale/superseded requests overwriting newer status.
        let is_current = state_for_task.active_request_id.read().await.as_deref()
            == Some(req_id_for_task.as_str());
        if !is_current {
            return;
        }
        *state_for_task.active_request_id.write().await = None;

        match result {
            Ok(full_text) => {
                if !full_text.trim().is_empty() {
                    let _ = state_for_task.db.append_message(
                        &conv_id_for_task,
                        ChatRole::Assistant,
                        &full_text,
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
            }
            Err(err) => {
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
            }
        }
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
    let open_pill = MenuItem::with_id(app, "open_pill", "Buka Floating Pill", true, None::<&str>)?;
    let toggle_cursor = MenuItem::with_id(
        app,
        "toggle_cursor",
        "Toggle AI Cursor (Orion)",
        true,
        None::<&str>,
    )?;
    let demo_cursor = MenuItem::with_id(
        app,
        "demo_cursor",
        "Tes Gerak AI Cursor",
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

    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Orion", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_pill,
            &sep1,
            &toggle_cursor,
            &demo_cursor,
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
        .tooltip("Orion — Personal AI Companion")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "open_pill" => toggle_pill_internal(app),
                "settings" => open_settings_internal(app),
                "quit" => app.exit(0),
                "toggle_cursor" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = toggle_ai_cursor(app.clone(), state).await;
                    });
                }
                "demo_cursor" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<AppState>();
                        let _ = demo_ai_cursor(app.clone(), state).await;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_pill_internal(app);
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
            let loaded = load_config(app.handle());
            let show_hello = loaded.preferences.show_hello_on_startup;
            let dot_pos = loaded.preferences.dot_position;
            let shortcut = loaded.preferences.shortcut.clone();
            let cursor_enabled = loaded.preferences.ai_cursor_enabled;

            let db = Arc::new(OrionDb::open_for_app(app.handle()));
            let app_state = AppState::new(loaded.preferences, loaded.providers, db);
            app.manage(app_state.clone());

            setup_tray(app.handle())?;

            // Register global shortcut (default: `Alt+Space`).
            if let Err(err) = register_shortcut_safe(app.handle(), &shortcut, None) {
                eprintln!("[Orion] {err}");
                let inner = app_state.inner.clone();
                let err_msg = err.clone();
                tauri::async_runtime::spawn(async move {
                    inner.write().await.shortcut_error = Some(err_msg);
                });
            }

            position_status_dot_with_size(app.handle(), dot_pos, false);
            position_pill(app.handle());
            setup_ai_cursor_window(app.handle(), cursor_enabled);

            if !show_hello {
                close_hello_window(app.handle().clone());
            }

            spawn_timer_watcher(app.handle().clone(), app_state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            get_preferences,
            update_preferences,
            set_snooze,
            clear_snooze,
            toggle_screen_awareness,
            toggle_voice_listening,
            toggle_auto_privacy,
            toggle_ai_cursor,
            get_cursor_state,
            move_ai_cursor,
            demo_ai_cursor,
            set_status_dot_expanded,
            allow_screen_temporarily,
            close_hello_window,
            toggle_pill_window,
            hide_pill_window,
            set_pill_height,
            open_settings_window,
            close_settings_window,
            list_provider_configs,
            save_provider_config,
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
            send_chat_message,
            cancel_active_chat,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Orion");
}
