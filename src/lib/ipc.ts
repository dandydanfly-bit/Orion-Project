import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type OrionStatus =
  | "standby"
  | "capturing"
  | "listening"
  | "thinking"
  | "offline"
  | "snooze"
  | "privacy_paused";

export type CursorMode = "idle" | "pointing" | "thinking" | "listening" | "hidden";

export type ProviderKind = "gemini" | "openai_compat" | "anthropic" | "ollama";

export type ThemeMode = "auto" | "dark" | "light";

export type DotPosition = "top_center" | "top_left" | "top_right";

export type VoiceMode = "push_to_talk" | "wake_word";

export interface ProviderConfig {
  id: string;
  label: string;
  kind: ProviderKind;
  base_url: string;
  model: string;
  fast_model?: string | null;
  requires_api_key: boolean;
  has_api_key: boolean;
  masked_api_key?: string | null;
}

export interface OrionPreferences {
  auto_start: boolean;
  show_hello_on_startup: boolean;
  theme: ThemeMode;
  dot_position: DotPosition;
  shortcut: string;
  screen_awareness_enabled: boolean;
  voice_listening_enabled: boolean;
  voice_languages: string[];
  voice_mode: VoiceMode;
  debounce_ms: number;
  auto_privacy_protect: boolean;
  proactive_cooldown_mins: number;
  active_provider_id: string;
  fast_provider_id?: string | null;
  ai_cursor_enabled: boolean;
  cursor_color: string;
}

export interface AppStateSnapshot {
  status: OrionStatus;
  last_error?: string | null;
  screen_awareness_enabled: boolean;
  voice_listening_enabled: boolean;
  auto_privacy_protect: boolean;
  ai_cursor_enabled: boolean;
  cursor_color: string;
  snooze_until_unix?: number | null;
  allow_once_until_unix?: number | null;
  active_provider_id: string;
  has_active_api_key: boolean;
  shortcut: string;
  theme: ThemeMode;
}

export interface CursorUpdateEvent {
  x: number;
  y: number;
  mode: CursorMode;
  label?: string | null;
  hint?: string | null;
  color?: string | null;
  visible: boolean;
}

export interface Attachment {
  mime_type: string;
  data_base64: string;
  file_name?: string | null;
}

export type ChatRole = "user" | "assistant" | "system";

export interface ChatMessage {
  role: ChatRole;
  content: string;
}

export interface ChatRequestPayload {
  user_message: string;
  system_prompt?: string;
  attach_screen_context?: boolean;
  dropped_files?: Attachment[];
  history?: ChatMessage[];
}

export interface AiChunkEvent {
  request_id: string;
  delta: string;
  done: boolean;
  error?: string | null;
}

export interface StatusChangedEvent {
  status: OrionStatus;
  last_error?: string | null;
  snooze_until_unix?: number | null;
  allow_once_until_unix?: number | null;
  auto_privacy_protect: boolean;
  screen_awareness_enabled: boolean;
  voice_listening_enabled: boolean;
  ai_cursor_enabled: boolean;
}

export const ORION_EVENTS = {
  STATUS_CHANGED: "orion://status-changed",
  AI_CHUNK: "orion://ai-chunk",
  PREFERENCES_UPDATED: "orion://preferences-updated",
  CURSOR_UPDATE: "orion://cursor-update",
} as const;

export const orionIpc = {
  getAppState: () => invoke<AppStateSnapshot>("get_app_state"),
  getPreferences: () => invoke<OrionPreferences>("get_preferences"),
  updatePreferences: (preferences: OrionPreferences) =>
    invoke<OrionPreferences>("update_preferences", { preferences }),

  setSnooze: (minutes: number) => invoke<AppStateSnapshot>("set_snooze", { minutes }),
  clearSnooze: () => invoke<AppStateSnapshot>("clear_snooze"),
  toggleScreenAwareness: () => invoke<AppStateSnapshot>("toggle_screen_awareness"),
  toggleVoiceListening: () => invoke<AppStateSnapshot>("toggle_voice_listening"),
  toggleAutoPrivacy: () => invoke<AppStateSnapshot>("toggle_auto_privacy"),
  toggleAiCursor: () => invoke<AppStateSnapshot>("toggle_ai_cursor"),
  getCursorState: () => invoke<CursorUpdateEvent>("get_cursor_state"),
  moveAiCursor: (x: number, y: number, mode: CursorMode, hint?: string | null) =>
    invoke<CursorUpdateEvent>("move_ai_cursor", { x, y, mode, hint: hint ?? null }),
  demoAiCursor: () => invoke<void>("demo_ai_cursor"),
  setStatusDotExpanded: (expanded: boolean) =>
    invoke<void>("set_status_dot_expanded", { expanded }),
  allowScreenTemporarily: (minutes: number) =>
    invoke<AppStateSnapshot>("allow_screen_temporarily", { minutes }),

  closeHelloWindow: () => invoke<void>("close_hello_window"),
  togglePillWindow: () => invoke<void>("toggle_pill_window"),
  hidePillWindow: () => invoke<void>("hide_pill_window"),
  setPillHeight: (height: number) => invoke<void>("set_pill_height", { height }),
  openSettingsWindow: () => invoke<void>("open_settings_window"),
  closeSettingsWindow: () => invoke<void>("close_settings_window"),

  listProviderConfigs: () => invoke<ProviderConfig[]>("list_provider_configs"),
  saveProviderConfig: (config: {
    id: string;
    label: string;
    kind: ProviderKind;
    base_url: string;
    model: string;
    fast_model?: string | null;
  }) => invoke<ProviderConfig[]>("save_provider_config", { config }),
  setActiveProvider: (providerId: string) =>
    invoke<AppStateSnapshot>("set_active_provider", { providerId }),
  saveApiKey: (providerId: string, apiKey: string) =>
    invoke<string>("save_api_key", { providerId, apiKey }),
  getMaskedApiKey: (providerId: string) =>
    invoke<string | null>("get_masked_api_key", { providerId }),
  deleteApiKey: (providerId: string) =>
    invoke<void>("delete_api_key", { providerId }),
  testProviderConnection: (providerId: string) =>
    invoke<string>("test_provider_connection", { providerId }),

  sendChatMessage: (payload: ChatRequestPayload) =>
    invoke<string>("send_chat_message", { payload }),
  cancelActiveChat: () => invoke<void>("cancel_active_chat"),
};

export function onStatusChanged(
  handler: (event: StatusChangedEvent) => void,
): Promise<UnlistenFn> {
  return listen<StatusChangedEvent>(ORION_EVENTS.STATUS_CHANGED, (e) => handler(e.payload));
}

export function onAiChunk(handler: (event: AiChunkEvent) => void): Promise<UnlistenFn> {
  return listen<AiChunkEvent>(ORION_EVENTS.AI_CHUNK, (e) => handler(e.payload));
}

export function onCursorUpdate(
  handler: (event: CursorUpdateEvent) => void,
): Promise<UnlistenFn> {
  return listen<CursorUpdateEvent>(ORION_EVENTS.CURSOR_UPDATE, (e) => handler(e.payload));
}

export function onPreferencesUpdated(
  handler: (prefs: OrionPreferences) => void,
): Promise<UnlistenFn> {
  return listen<OrionPreferences>(ORION_EVENTS.PREFERENCES_UPDATED, (e) => handler(e.payload));
}
