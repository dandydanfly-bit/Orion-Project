use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, RwLock};

use crate::audio::AudioRecorder;
use crate::privacy::ActiveWindowInfo;
use crate::proactive::ProactiveEngine;
use crate::storage::db::OrionDb;

pub const EVENT_STATUS_CHANGED: &str = "orion://status-changed";
pub const EVENT_AI_CHUNK: &str = "orion://ai-chunk";
pub const EVENT_PREFERENCES_UPDATED: &str = "orion://preferences-updated";
pub const EVENT_CURSOR_UPDATE: &str = "orion://cursor-update";
pub const EVENT_CURSORS_BATCH: &str = "orion://cursors-batch";
pub const EVENT_PILL_PREFILL: &str = "orion://pill-prefill";
pub const EVENT_VOICE_TRANSCRIPT: &str = "orion://voice-transcript";
pub const EVENT_AGENT_CONFIRM: &str = "orion://agent-confirm";
pub const EVENT_AGENT_PLAN: &str = "orion://agent-plan";
pub const EVENT_TAKEOVER_BORDER: &str = "orion://takeover-border";

pub const MAX_AI_CURSORS: usize = 10;

/// Global runtime status reflected by the Status Dot indicator.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrionStatus {
    Standby,
    Capturing,
    Listening,
    Thinking,
    Offline,
    Snooze,
    PrivacyPaused,
}

/// Visual mode of the multiplayer-style AI Companion Cursor (`ai-cursor`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CursorMode {
    Idle,
    Pointing,
    Thinking,
    Listening,
    WaitingApproval,
    Error,
    Hidden,
}

/// Co-Pilot execution mode (`v2.0.0` Fase 1):
/// - `Watch`: read-only advisor, never clicks/types/opens apps.
/// - `Assist` (default): works in background & waits for user idle >= 3s before input actions.
/// - `Takeover`: full desktop control with visible screen border & `Ctrl+Alt+O` kill-switch.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    Watch,
    Assist,
    Takeover,
}

/// 3-level Screen Privacy (`v2.0.0` Fase 2):
/// - `Strict`: pauses capture on sensitive apps + purges RAM frame.
/// - `SmartBlur`: applies local pixel blur on configured sensitive zones before JPEG encode.
/// - `Off`: sees screen as-is (with explicit user warning).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyLevel {
    Strict,
    SmartBlur,
    Off,
}

/// Normalized (`0.0..=1.0`) screen rectangle blurred locally on-device in `SmartBlur` mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlurZone {
    pub id: String,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorUpdateEvent {
    pub x: f64,
    pub y: f64,
    pub mode: CursorMode,
    pub label: Option<String>,
    pub hint: Option<String>,
    pub color: Option<String>,
    pub visible: bool,
}

/// One named cursor inside the 1–10 multiplayer AI Cursor Swarm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorAgent {
    pub id: String,
    pub label: String,
    pub color: String,
    pub x: f64,
    pub y: f64,
    pub mode: CursorMode,
    pub hint: Option<String>,
    pub visible: bool,
}

pub fn default_cursor_roster(primary_color: &str) -> Vec<CursorAgent> {
    let specs: [(&str, &str, &str, f64, f64); MAX_AI_CURSORS] = [
        ("orion", "Orion", primary_color, 160.0, 120.0),
        ("scout", "Scout", "#6c7f94", 320.0, 180.0),
        ("docs", "Docs", "#59826e", 480.0, 220.0),
        ("review", "Review", "#9a825a", 640.0, 160.0),
        ("debug", "Debug", "#946161", 280.0, 340.0),
        ("design", "Design", "#7d6e87", 520.0, 380.0),
        ("perf", "Perf", "#5a808f", 740.0, 320.0),
        ("guard", "Guard", "#8a7e5e", 420.0, 480.0),
        ("test", "Test", "#607d6b", 680.0, 460.0),
        ("synth", "Synth", "#777085", 860.0, 240.0),
    ];
    specs
        .iter()
        .enumerate()
        .map(|(i, &(id, label, color, x, y))| CursorAgent {
            id: id.to_string(),
            label: label.to_string(),
            color: color.to_string(),
            x,
            y,
            mode: CursorMode::Idle,
            hint: None,
            visible: i == 0,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Gemini,
    OpenAiCompat,
    Anthropic,
    Ollama,
    Demo,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    Auto,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DotPosition {
    TopCenter,
    TopLeft,
    TopRight,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VoiceMode {
    PushToTalk,
    WakeWord,
    FullMic,
}

/// Non-secret metadata for a BYOK AI provider. API keys live strictly in OS Keychain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: String,
    pub label: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub fast_model: Option<String>,
}

impl ProviderConfig {
    pub fn requires_api_key(&self) -> bool {
        !matches!(self.kind, ProviderKind::Ollama | ProviderKind::Demo)
    }

    pub fn is_local(&self) -> bool {
        matches!(self.kind, ProviderKind::Ollama | ProviderKind::Demo)
    }
}

/// Frontend-safe provider descriptor including masked key status only.
#[derive(Debug, Clone, Serialize)]
pub struct ProviderConfigView {
    pub id: String,
    pub label: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub fast_model: Option<String>,
    pub requires_api_key: bool,
    pub has_api_key: bool,
    pub masked_api_key: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_one_u8() -> u8 {
    1
}

fn default_agent_mode() -> AgentMode {
    AgentMode::Assist
}

fn default_privacy_level() -> PrivacyLevel {
    PrivacyLevel::Strict
}

fn default_six_u8() -> u8 {
    12
}

fn default_cursor_color() -> String {
    "#5b7996".to_string()
}

/// Non-secret user preferences persisted locally.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrionPreferences {
    pub auto_start: bool,
    pub show_hello_on_startup: bool,
    pub theme: ThemeMode,
    pub dot_position: DotPosition,
    pub shortcut: String,
    pub screen_awareness_enabled: bool,
    pub voice_listening_enabled: bool,
    pub voice_languages: Vec<String>,
    pub voice_mode: VoiceMode,
    pub debounce_ms: u64,
    pub auto_privacy_protect: bool,
    pub proactive_cooldown_mins: u64,
    pub active_provider_id: String,
    pub fast_provider_id: Option<String>,
    #[serde(default = "default_true")]
    pub ai_cursor_enabled: bool,
    #[serde(default = "default_cursor_color")]
    pub cursor_color: String,
    #[serde(default)]
    pub has_completed_onboarding: bool,
    #[serde(default)]
    pub redact_emails: bool,
    #[serde(default)]
    pub sensitive_apps: Vec<String>,
    #[serde(default = "default_true")]
    pub double_ctrl_enabled: bool,
    #[serde(default)]
    pub auto_speak_tts: bool,
    #[serde(default = "default_one_u8")]
    pub max_ai_cursors: u8,
    #[serde(default = "default_true")]
    pub share_system_specs: bool,
    #[serde(default = "default_true")]
    pub os_agent_enabled: bool,
    #[serde(default)]
    pub proactive_cursor_enabled: bool,
    #[serde(default = "default_agent_mode")]
    pub agent_mode: AgentMode,
    #[serde(default = "default_privacy_level")]
    pub privacy_level: PrivacyLevel,
    #[serde(default)]
    pub blur_zones: Vec<BlurZone>,
    #[serde(default = "default_true")]
    pub confirm_dangerous_actions: bool,
    #[serde(default)]
    pub daily_token_budget: u64,
    #[serde(default)]
    pub full_access_mode: bool,
    #[serde(default = "default_true")]
    pub autonomous_loop_enabled: bool,
    #[serde(default = "default_six_u8")]
    pub max_agent_steps: u8,
}

impl Default for OrionPreferences {
    fn default() -> Self {
        Self {
            auto_start: false,
            show_hello_on_startup: true,
            theme: ThemeMode::Auto,
            dot_position: DotPosition::TopCenter,
            shortcut: "Alt+Space".to_string(),
            screen_awareness_enabled: true,
            voice_listening_enabled: false,
            voice_languages: vec![
                "id".to_string(),
                "en".to_string(),
                "zh".to_string(),
                "tl".to_string(),
            ],
            voice_mode: VoiceMode::PushToTalk,
            debounce_ms: 1800,
            auto_privacy_protect: true,
            proactive_cooldown_mins: 10,
            active_provider_id: "gemini".to_string(),
            fast_provider_id: None,
            ai_cursor_enabled: false,
            cursor_color: default_cursor_color(),
            has_completed_onboarding: false,
            redact_emails: false,
            sensitive_apps: Vec::new(),
            double_ctrl_enabled: true,
            auto_speak_tts: false,
            max_ai_cursors: 1,
            share_system_specs: true,
            os_agent_enabled: true,
            proactive_cursor_enabled: false,
            agent_mode: AgentMode::Assist,
            privacy_level: PrivacyLevel::Strict,
            blur_zones: Vec::new(),
            confirm_dangerous_actions: true,
            daily_token_budget: 0,
            full_access_mode: false,
            autonomous_loop_enabled: true,
            max_agent_steps: 12,
        }
    }
}

pub fn default_providers() -> Vec<ProviderConfig> {
    vec![
        ProviderConfig {
            id: "gemini".to_string(),
            label: "Google Gemini".to_string(),
            kind: ProviderKind::Gemini,
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            model: "gemini-3.8-flash".to_string(),
            fast_model: Some("gemini-3.5-flash-lite".to_string()),
        },
        ProviderConfig {
            id: "openai".to_string(),
            label: "OpenAI".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.openai.com/v1".to_string(),
            model: "gpt-4o-mini".to_string(),
            fast_model: Some("gpt-4o-mini".to_string()),
        },
        ProviderConfig {
            id: "anthropic".to_string(),
            label: "Anthropic Claude".to_string(),
            kind: ProviderKind::Anthropic,
            base_url: "https://api.anthropic.com/v1".to_string(),
            model: "claude-sonnet-4-20250514".to_string(),
            fast_model: Some("claude-3-5-haiku-latest".to_string()),
        },
        ProviderConfig {
            id: "groq".to_string(),
            label: "Groq (Free/Fast)".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.groq.com/openai/v1".to_string(),
            model: "openai/gpt-oss-20b".to_string(),
            fast_model: Some("openai/gpt-oss-20b".to_string()),
        },
        ProviderConfig {
            id: "openrouter".to_string(),
            label: "OpenRouter".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://openrouter.ai/api/v1".to_string(),
            model: "openrouter/free".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "deepseek".to_string(),
            label: "DeepSeek".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.deepseek.com/v1".to_string(),
            model: "deepseek-chat".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "together".to_string(),
            label: "Together AI".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.together.xyz/v1".to_string(),
            model: "meta-llama/Llama-3.3-70B-Instruct-Turbo".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "mistral".to_string(),
            label: "Mistral AI".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.mistral.ai/v1".to_string(),
            model: "mistral-small-latest".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "xai".to_string(),
            label: "xAI Grok".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.x.ai/v1".to_string(),
            model: "grok-2-latest".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "fireworks".to_string(),
            label: "Fireworks AI".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.fireworks.ai/inference/v1".to_string(),
            model: "accounts/fireworks/models/llama-v3p3-70b-instruct".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "ollama".to_string(),
            label: "Ollama (Local)".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:11434/v1".to_string(),
            model: "llama3.2".to_string(),
            fast_model: None,
        },
        ProviderConfig {
            id: "lmstudio".to_string(),
            label: "LM Studio (Local)".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:1234/v1".to_string(),
            model: "local-model".to_string(),
            fast_model: None,
        },
    ]
}

/// Single-slot in-memory screen frame buffer (zero disk persistence).
#[derive(Debug, Clone)]
pub struct ScreenFrame {
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub captured_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusChangedEvent {
    pub status: OrionStatus,
    pub last_error: Option<String>,
    pub snooze_until_unix: Option<u64>,
    pub allow_once_until_unix: Option<u64>,
    pub auto_privacy_protect: bool,
    pub screen_awareness_enabled: bool,
    pub voice_listening_enabled: bool,
    pub ai_cursor_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppStateSnapshot {
    pub status: OrionStatus,
    pub last_error: Option<String>,
    pub screen_awareness_enabled: bool,
    pub voice_listening_enabled: bool,
    pub auto_privacy_protect: bool,
    pub ai_cursor_enabled: bool,
    pub cursor_color: String,
    pub snooze_until_unix: Option<u64>,
    pub allow_once_until_unix: Option<u64>,
    pub active_provider_id: String,
    pub has_active_api_key: bool,
    pub shortcut: String,
    pub shortcut_error: Option<String>,
    pub theme: ThemeMode,
    pub has_completed_onboarding: bool,
    pub max_ai_cursors: u8,
    pub share_system_specs: bool,
    pub os_agent_enabled: bool,
    pub proactive_cursor_enabled: bool,
    pub agent_mode: AgentMode,
    pub privacy_level: PrivacyLevel,
    pub confirm_dangerous_actions: bool,
    pub daily_token_budget: u64,
    pub full_access_mode: bool,
    pub autonomous_loop_enabled: bool,
    pub max_agent_steps: u8,
}

pub struct CoreState {
    pub preferences: OrionPreferences,
    pub providers: Vec<ProviderConfig>,
    pub active_activity: Option<OrionStatus>,
    pub privacy_guard_paused: bool,
    pub snooze_until_unix: Option<u64>,
    pub allow_once_until_unix: Option<u64>,
    pub last_error: Option<String>,
    pub shortcut_error: Option<String>,
    pub last_active_window: Option<ActiveWindowInfo>,
    pub cursor_x: f64,
    pub cursor_y: f64,
    pub cursor_mode: CursorMode,
    pub cursor_hint: Option<String>,
    pub cursors: Vec<CursorAgent>,
}

impl CoreState {
    pub fn new(preferences: OrionPreferences, providers: Vec<ProviderConfig>) -> Self {
        let cursors = default_cursor_roster(&preferences.cursor_color);
        Self {
            preferences,
            providers,
            active_activity: None,
            privacy_guard_paused: false,
            snooze_until_unix: None,
            allow_once_until_unix: None,
            last_error: None,
            shortcut_error: None,
            last_active_window: None,
            cursor_x: 160.0,
            cursor_y: 120.0,
            cursor_mode: CursorMode::Idle,
            cursor_hint: None,
            cursors,
        }
    }

    pub fn now_unix() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Expires past timers and returns true if anything changed.
    pub fn prune_expired_timers(&mut self) -> bool {
        let now = Self::now_unix();
        let mut changed = false;

        if let Some(until) = self.snooze_until_unix {
            if now >= until {
                self.snooze_until_unix = None;
                changed = true;
            }
        }
        if let Some(until) = self.allow_once_until_unix {
            if now >= until {
                self.allow_once_until_unix = None;
                changed = true;
            }
        }
        changed
    }

    pub fn is_snoozed(&self) -> bool {
        self.snooze_until_unix
            .map(|until| Self::now_unix() < until)
            .unwrap_or(false)
    }

    pub fn is_allow_once_active(&self) -> bool {
        self.allow_once_until_unix
            .map(|until| Self::now_unix() < until)
            .unwrap_or(false)
    }

    /// Resolves the effective Status Dot state with clear precedence.
    pub fn resolve_status(&self) -> OrionStatus {
        if self.is_snoozed() {
            return OrionStatus::Snooze;
        }
        if let Some(activity) = self.active_activity {
            return activity;
        }
        if self.privacy_guard_paused
            && self.preferences.auto_privacy_protect
            && !self.is_allow_once_active()
        {
            return OrionStatus::PrivacyPaused;
        }
        OrionStatus::Standby
    }

    pub fn active_provider(&self) -> Option<&ProviderConfig> {
        self.providers
            .iter()
            .find(|p| p.id == self.preferences.active_provider_id)
            .or_else(|| self.providers.first())
    }

    pub fn fast_provider(&self) -> Option<&ProviderConfig> {
        if let Some(fast_id) = &self.preferences.fast_provider_id {
            if let Some(found) = self.providers.iter().find(|p| &p.id == fast_id) {
                return Some(found);
            }
        }
        self.active_provider()
    }

    pub fn status_event(&self) -> StatusChangedEvent {
        StatusChangedEvent {
            status: self.resolve_status(),
            last_error: self.last_error.clone(),
            snooze_until_unix: self.snooze_until_unix,
            allow_once_until_unix: self.allow_once_until_unix,
            auto_privacy_protect: self.preferences.auto_privacy_protect,
            screen_awareness_enabled: self.preferences.screen_awareness_enabled,
            voice_listening_enabled: self.preferences.voice_listening_enabled,
            ai_cursor_enabled: self.preferences.ai_cursor_enabled,
        }
    }

    pub fn cursor_event(&self) -> CursorUpdateEvent {
        let visible = self.preferences.ai_cursor_enabled
            && !self.is_snoozed()
            && self.cursor_mode != CursorMode::Hidden;
        CursorUpdateEvent {
            x: self.cursor_x,
            y: self.cursor_y,
            mode: if visible {
                self.cursor_mode
            } else {
                CursorMode::Hidden
            },
            label: Some("Orion".to_string()),
            hint: self.cursor_hint.clone(),
            color: Some(self.preferences.cursor_color.clone()),
            visible,
        }
    }

    pub fn cursor_batch_event(&self) -> Vec<CursorAgent> {
        let enabled = self.preferences.ai_cursor_enabled && !self.is_snoozed();
        let cap = (self.preferences.max_ai_cursors as usize).clamp(1, MAX_AI_CURSORS);
        self.cursors
            .iter()
            .enumerate()
            .take(cap)
            .map(|(i, agent)| {
                let mut c = agent.clone();
                if i == 0 {
                    c.x = self.cursor_x;
                    c.y = self.cursor_y;
                    c.color = self.preferences.cursor_color.clone();
                    c.mode = if enabled {
                        self.cursor_mode
                    } else {
                        CursorMode::Hidden
                    };
                    c.hint = self.cursor_hint.clone();
                    c.visible = enabled && self.cursor_mode != CursorMode::Hidden;
                } else {
                    c.visible = enabled && agent.visible && agent.mode != CursorMode::Hidden;
                }
                c
            })
            .collect()
    }

    pub fn snapshot(&self, has_active_api_key: bool) -> AppStateSnapshot {
        AppStateSnapshot {
            status: self.resolve_status(),
            last_error: self.last_error.clone(),
            screen_awareness_enabled: self.preferences.screen_awareness_enabled,
            voice_listening_enabled: self.preferences.voice_listening_enabled,
            auto_privacy_protect: self.preferences.auto_privacy_protect,
            ai_cursor_enabled: self.preferences.ai_cursor_enabled,
            cursor_color: self.preferences.cursor_color.clone(),
            snooze_until_unix: self.snooze_until_unix,
            allow_once_until_unix: self.allow_once_until_unix,
            active_provider_id: self.preferences.active_provider_id.clone(),
            has_active_api_key,
            shortcut: self.preferences.shortcut.clone(),
            shortcut_error: self.shortcut_error.clone(),
            theme: self.preferences.theme,
            has_completed_onboarding: self.preferences.has_completed_onboarding,
            max_ai_cursors: self.preferences.max_ai_cursors.clamp(1, MAX_AI_CURSORS as u8),
            share_system_specs: self.preferences.share_system_specs,
            os_agent_enabled: self.preferences.os_agent_enabled,
            proactive_cursor_enabled: self.preferences.proactive_cursor_enabled,
            agent_mode: self.preferences.agent_mode,
            privacy_level: self.preferences.privacy_level,
            confirm_dangerous_actions: self.preferences.confirm_dangerous_actions,
            daily_token_budget: self.preferences.daily_token_budget,
            full_access_mode: self.preferences.full_access_mode,
            autonomous_loop_enabled: self.preferences.autonomous_loop_enabled,
            max_agent_steps: self.preferences.max_agent_steps.clamp(1, 20),
        }
    }
}

/// Shared, thread-safe Tauri managed state.
#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<RwLock<CoreState>>,
    pub db: Arc<OrionDb>,
    pub audio: Arc<AudioRecorder>,
    pub double_ctrl_flag: Arc<AtomicBool>,
    pub emergency_stop: Arc<AtomicBool>,
    pub proactive: Arc<Mutex<ProactiveEngine>>,
    pub last_screen_frame: Arc<Mutex<Option<ScreenFrame>>>,
    pub cached_system_summary: Arc<RwLock<Option<String>>>,
    pub active_scheduled_tasks: Arc<std::sync::atomic::AtomicUsize>,
    pub active_chat_abort: Arc<Mutex<Option<JoinHandle<()>>>>,
    pub active_request_id: Arc<RwLock<Option<String>>>,
}

impl AppState {
    pub fn new(
        preferences: OrionPreferences,
        providers: Vec<ProviderConfig>,
        db: Arc<OrionDb>,
    ) -> Self {
        let double_ctrl_flag = Arc::new(AtomicBool::new(preferences.double_ctrl_enabled));
        Self {
            inner: Arc::new(RwLock::new(CoreState::new(preferences, providers))),
            db,
            audio: Arc::new(AudioRecorder::new()),
            double_ctrl_flag,
            emergency_stop: Arc::new(AtomicBool::new(false)),
            proactive: Arc::new(Mutex::new(ProactiveEngine::default())),
            last_screen_frame: Arc::new(Mutex::new(None)),
            cached_system_summary: Arc::new(RwLock::new(None)),
            active_scheduled_tasks: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            active_chat_abort: Arc::new(Mutex::new(None)),
            active_request_id: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn emit_status(&self, app: &AppHandle) {
        let (status_ev, cursor_ev, batch) = {
            let guard = self.inner.read().await;
            (guard.status_event(), guard.cursor_event(), guard.cursor_batch_event())
        };
        let _ = app.emit(EVENT_STATUS_CHANGED, status_ev);
        let _ = app.emit(EVENT_CURSOR_UPDATE, cursor_ev);
        let _ = app.emit(EVENT_CURSORS_BATCH, batch);
    }

    pub async fn emit_cursor(&self, app: &AppHandle) {
        let (cursor_ev, batch) = {
            let guard = self.inner.read().await;
            (guard.cursor_event(), guard.cursor_batch_event())
        };
        let _ = app.emit(EVENT_CURSOR_UPDATE, cursor_ev);
        let _ = app.emit(EVENT_CURSORS_BATCH, batch);
    }

    pub async fn set_activity(
        &self,
        app: &AppHandle,
        activity: Option<OrionStatus>,
        error: Option<String>,
    ) {
        let (status_ev, cursor_ev, batch) = {
            let mut guard = self.inner.write().await;
            guard.active_activity = activity;
            guard.last_error = error;
            guard.cursor_mode = match activity {
                Some(OrionStatus::Thinking) => CursorMode::Thinking,
                Some(OrionStatus::Listening) => CursorMode::Listening,
                Some(OrionStatus::Capturing) => CursorMode::Pointing,
                _ => CursorMode::Idle,
            };
            (guard.status_event(), guard.cursor_event(), guard.cursor_batch_event())
        };
        let _ = app.emit(EVENT_STATUS_CHANGED, status_ev);
        let _ = app.emit(EVENT_CURSOR_UPDATE, cursor_ev);
        let _ = app.emit(EVENT_CURSORS_BATCH, batch);
    }

    pub async fn cancel_active_chat(&self) {
        *self.active_request_id.write().await = None;
        let mut guard = self.active_chat_abort.lock().await;
        if let Some(handle) = guard.take() {
            handle.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_roster_supports_up_to_ten_distinct_agents() {
        let mut core = CoreState::new(OrionPreferences::default(), default_providers());
        assert_eq!(core.cursors.len(), MAX_AI_CURSORS);
        assert!(!core.preferences.ai_cursor_enabled);
        assert!(!core.preferences.proactive_cursor_enabled);
        assert_eq!(core.cursor_batch_event().len(), 1);
        assert!(!core.cursor_batch_event()[0].visible);

        core.preferences.ai_cursor_enabled = true;
        core.preferences.max_ai_cursors = 10;
        for a in &mut core.cursors {
            a.visible = true;
        }
        let batch = core.cursor_batch_event();
        assert_eq!(batch.len(), 10);
        assert!(batch.iter().all(|c| c.visible));

        // Clamp values > 10 down to 10
        core.preferences.max_ai_cursors = 99;
        assert_eq!(core.cursor_batch_event().len(), 10);
    }
}
