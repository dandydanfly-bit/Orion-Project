use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, RwLock};

pub const EVENT_STATUS_CHANGED: &str = "orion://status-changed";
pub const EVENT_AI_CHUNK: &str = "orion://ai-chunk";
pub const EVENT_PREFERENCES_UPDATED: &str = "orion://preferences-updated";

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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Gemini,
    OpenAiCompat,
    Anthropic,
    Ollama,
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
        !matches!(self.kind, ProviderKind::Ollama)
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
}

impl Default for OrionPreferences {
    fn default() -> Self {
        Self {
            auto_start: false,
            show_hello_on_startup: true,
            theme: ThemeMode::Auto,
            dot_position: DotPosition::TopCenter,
            shortcut: "CommandOrControl+Space".to_string(),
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
            model: "gemini-2.5-flash".to_string(),
            fast_model: Some("gemini-2.5-flash".to_string()),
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
            id: "groq".to_string(),
            label: "Groq (Fast)".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://api.groq.com/openai/v1".to_string(),
            model: "llama-3.3-70b-versatile".to_string(),
            fast_model: Some("llama-3.1-8b-instant".to_string()),
        },
        ProviderConfig {
            id: "openrouter".to_string(),
            label: "OpenRouter".to_string(),
            kind: ProviderKind::OpenAiCompat,
            base_url: "https://openrouter.ai/api/v1".to_string(),
            model: "google/gemini-2.5-flash".to_string(),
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
    ]
}

/// Single-slot in-memory screen frame buffer (zero disk persistence).
/// Populated by `screen/` in Tahap 4.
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
}

#[derive(Debug, Clone, Serialize)]
pub struct AppStateSnapshot {
    pub status: OrionStatus,
    pub last_error: Option<String>,
    pub screen_awareness_enabled: bool,
    pub voice_listening_enabled: bool,
    pub auto_privacy_protect: bool,
    pub snooze_until_unix: Option<u64>,
    pub allow_once_until_unix: Option<u64>,
    pub active_provider_id: String,
    pub has_active_api_key: bool,
    pub shortcut: String,
}

pub struct CoreState {
    pub preferences: OrionPreferences,
    pub providers: Vec<ProviderConfig>,
    pub active_activity: Option<OrionStatus>, // Capturing / Listening / Thinking / Offline
    pub privacy_guard_paused: bool,
    pub snooze_until_unix: Option<u64>,
    pub allow_once_until_unix: Option<u64>,
    pub last_error: Option<String>,
}

impl CoreState {
    pub fn new(preferences: OrionPreferences, providers: Vec<ProviderConfig>) -> Self {
        Self {
            preferences,
            providers,
            active_activity: None,
            privacy_guard_paused: false,
            snooze_until_unix: None,
            allow_once_until_unix: None,
            last_error: None,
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

    pub fn status_event(&self) -> StatusChangedEvent {
        StatusChangedEvent {
            status: self.resolve_status(),
            last_error: self.last_error.clone(),
            snooze_until_unix: self.snooze_until_unix,
            allow_once_until_unix: self.allow_once_until_unix,
            auto_privacy_protect: self.preferences.auto_privacy_protect,
            screen_awareness_enabled: self.preferences.screen_awareness_enabled,
            voice_listening_enabled: self.preferences.voice_listening_enabled,
        }
    }

    pub fn snapshot(&self, has_active_api_key: bool) -> AppStateSnapshot {
        AppStateSnapshot {
            status: self.resolve_status(),
            last_error: self.last_error.clone(),
            screen_awareness_enabled: self.preferences.screen_awareness_enabled,
            voice_listening_enabled: self.preferences.voice_listening_enabled,
            auto_privacy_protect: self.preferences.auto_privacy_protect,
            snooze_until_unix: self.snooze_until_unix,
            allow_once_until_unix: self.allow_once_until_unix,
            active_provider_id: self.preferences.active_provider_id.clone(),
            has_active_api_key,
            shortcut: self.preferences.shortcut.clone(),
        }
    }
}

/// Shared, thread-safe Tauri managed state.
#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<RwLock<CoreState>>,
    pub last_screen_frame: Arc<Mutex<Option<ScreenFrame>>>,
    pub active_chat_abort: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl AppState {
    pub fn new(preferences: OrionPreferences, providers: Vec<ProviderConfig>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(CoreState::new(preferences, providers))),
            last_screen_frame: Arc::new(Mutex::new(None)),
            active_chat_abort: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn emit_status(&self, app: &AppHandle) {
        let event = {
            let guard = self.inner.read().await;
            guard.status_event()
        };
        let _ = app.emit(EVENT_STATUS_CHANGED, event);
    }

    pub async fn set_activity(&self, app: &AppHandle, activity: Option<OrionStatus>, error: Option<String>) {
        let event = {
            let mut guard = self.inner.write().await;
            guard.active_activity = activity;
            guard.last_error = error;
            guard.status_event()
        };
        let _ = app.emit(EVENT_STATUS_CHANGED, event);
    }

    pub async fn cancel_active_chat(&self) {
        let mut guard = self.active_chat_abort.lock().await;
        if let Some(handle) = guard.take() {
            handle.abort();
        }
    }
}
