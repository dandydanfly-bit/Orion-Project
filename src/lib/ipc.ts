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

export type CursorMode =
  | "idle"
  | "pointing"
  | "thinking"
  | "listening"
  | "waiting_approval"
  | "error"
  | "hidden";

export type AgentMode = "watch" | "assist" | "takeover";

export type PrivacyLevel = "strict" | "smart_blur" | "off";

export interface BlurZone {
  id: string;
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ActionAuditRow {
  id: number;
  created_at_unix: number;
  user_command: string;
  action_label: string;
  ok: boolean;
  output_summary: string;
}

export interface UserMemoryRow {
  id: string;
  content: string;
  created_at_unix: number;
}

export interface AgentConfirmEvent {
  request_id: string;
  label: string;
  action: Record<string, unknown>;
}

export type ProviderKind = "gemini" | "openai_compat" | "anthropic" | "ollama" | "demo";

export type ThemeMode = "auto" | "dark" | "light";

export type DotPosition = "top_center" | "top_left" | "top_right";

export type VoiceMode = "push_to_talk" | "wake_word" | "full_mic";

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
  has_completed_onboarding: boolean;
  redact_emails: boolean;
  sensitive_apps: string[];
  double_ctrl_enabled: boolean;
  auto_speak_tts: boolean;
  max_ai_cursors: number;
  share_system_specs: boolean;
  os_agent_enabled: boolean;
  proactive_cursor_enabled: boolean;
  agent_mode: AgentMode;
  privacy_level: PrivacyLevel;
  blur_zones?: BlurZone[];
  confirm_dangerous_actions: boolean;
  daily_token_budget: number;
  full_access_mode: boolean;
  autonomous_loop_enabled: boolean;
  max_agent_steps: number;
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
  shortcut_error?: string | null;
  theme: ThemeMode;
  has_completed_onboarding: boolean;
  max_ai_cursors: number;
  share_system_specs: boolean;
  os_agent_enabled: boolean;
  proactive_cursor_enabled: boolean;
  agent_mode: AgentMode;
  privacy_level: PrivacyLevel;
  blur_zones?: BlurZone[];
  confirm_dangerous_actions: boolean;
  daily_token_budget: number;
  full_access_mode: boolean;
  autonomous_loop_enabled: boolean;
  max_agent_steps: number;
}

export interface CursorAgent {
  id: string;
  label: string;
  color: string;
  x: number;
  y: number;
  mode: CursorMode;
  hint?: string | null;
  visible: boolean;
}

export interface LiveTelemetrySnapshot {
  cpu_pct: number;
  cpu_brand: string;
  cpu_cores: number;
  ram_used_gb: number;
  ram_free_gb: number;
  ram_total_gb: number;
  ram_used_pct: number;
  gpu_name?: string | null;
  gpu_pct?: number | null;
  gpu_temp_c?: number | null;
  sys_temp_c?: number | null;
  vram_used_gb?: number | null;
  vram_total_gb?: number | null;
  disk_free_gb: number;
  disk_total_gb: number;
  battery_pct?: number | null;
  battery_charging: boolean;
  active_provider_id: string;
  active_provider_label: string;
  active_model: string;
  failover_ready_count: number;
  memory_count: number;
  scheduled_count: number;
  tool_count: number;
  omega_active: boolean;
  voice_mode: VoiceMode;
  voice_listening_enabled: boolean;
  auto_privacy_protect: boolean;
}

export interface NowPlayingSnapshot {
  has_session: boolean;
  playing: boolean;
  title: string;
  artist: string;
  album: string;
  source: string;
  position_secs: number;
  duration_secs: number;
  artwork_data_url?: string | null;
}

export interface LyricsResult {
  found: boolean;
  track_name: string;
  artist_name: string;
  synced_lyrics?: string | null;
  plain_lyrics?: string | null;
  source: string;
}

export interface WeatherDayForecast {
  date: string;
  condition: string;
  weather_code: number;
  temp_min_c: number;
  temp_max_c: number;
  rain_prob_pct: number;
}

export interface WeatherSnapshot {
  city: string;
  country: string;
  temp_c: number;
  feels_like_c: number;
  humidity: number;
  wind_kmh: number;
  condition: string;
  weather_code: number;
  days: WeatherDayForecast[];
}

export interface SystemSpecsSnapshot {
  os_name: string;
  os_version: string;
  arch: string;
  hostname: string;
  cpu_brand: string;
  cpu_cores: number;
  total_ram_gb: number;
  available_ram_gb: number;
  used_ram_pct: number;
  disk_total_gb: number;
  disk_free_gb: number;
  gpu_name?: string | null;
  recommended_local_tier: string;
  recommended_model: string;
  summary_line: string;
}

export interface LocalModelInfo {
  name: string;
  size_gb?: number | null;
}

export interface LocalAiInstance {
  id: string;
  label: string;
  kind: ProviderKind;
  base_url: string;
  installed_on_disk: boolean;
  running: boolean;
  models: LocalModelInfo[];
  install_hint: string;
}

export interface LocalAiDiscoveryReport {
  system: SystemSpecsSnapshot;
  local_ais: LocalAiInstance[];
  scanned_at_unix: number;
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

export interface ProactiveOfferEvent {
  title: string;
  message: string;
  context_prompt: string;
  window_title: string;
}

export interface RedactionReport {
  redacted_text: string;
  total_redactions: number;
  categories: string[];
}

export interface ScreenPreviewResult {
  ok: boolean;
  mime_type?: string | null;
  data_base64?: string | null;
  privacy_level: PrivacyLevel;
  manual_blur_zones: number;
  auto_password_blurs: number;
  size_kb: number;
  message: string;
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

export interface ConversationSummary {
  id: string;
  title: string;
  created_at_unix: number;
  updated_at_unix: number;
  message_count: number;
}

export interface StoredMessage {
  id: string;
  conversation_id: string;
  role: ChatRole;
  content: string;
  attachment_names: string[];
  provider_id?: string | null;
  created_at_unix: number;
}

export interface DailyUsageRow {
  date_key: string;
  provider_id: string;
  request_count: number;
  est_input_chars: number;
  est_output_chars: number;
  est_total_tokens: number;
}

export interface ChatRequestPayload {
  user_message: string;
  conversation_id?: string | null;
  system_prompt?: string;
  attach_screen_context?: boolean;
  dropped_files?: Attachment[];
  history?: ChatMessage[];
}

export interface ChatDispatchResult {
  request_id: string;
  conversation_id: string;
}

export interface AiChunkEvent {
  request_id: string;
  conversation_id: string;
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

export interface AgentActionResultEvent {
  request_id: string;
  step: number;
  total: number;
  label: string;
  ok: boolean;
  output: string;
}

export interface AgentPlanStep {
  step: number;
  label: string;
  status:
    | "pending"
    | "waiting_idle"
    | "waiting_approval"
    | "running"
    | "verifying"
    | "done"
    | "failed"
    | "stopped";
  detail?: string | null;
}

export interface AgentPlanEvent {
  request_id: string;
  title: string;
  total: number;
  steps: AgentPlanStep[];
  state: "running" | "done" | "failed" | "stopped";
  summary?: string | null;
}

export const ORION_EVENTS = {
  STATUS_CHANGED: "orion://status-changed",
  AI_CHUNK: "orion://ai-chunk",
  PREFERENCES_UPDATED: "orion://preferences-updated",
  CURSOR_UPDATE: "orion://cursor-update",
  CURSORS_BATCH: "orion://cursors-batch",
  PROACTIVE_OFFER: "orion://proactive-offer",
  PILL_PREFILL: "orion://pill-prefill",
  VOICE_TRANSCRIPT: "orion://voice-transcript",
  AGENT_ACTION: "orion://agent-action",
  AGENT_CONFIRM: "orion://agent-confirm",
  AGENT_PLAN: "orion://agent-plan",
  TAKEOVER_BORDER: "orion://takeover-border",
} as const;

export const orionIpc = {
  getAppState: () => invoke<AppStateSnapshot>("get_app_state"),
  getLiveTelemetry: () => invoke<LiveTelemetrySnapshot>("get_live_telemetry"),
  getPreferences: () => invoke<OrionPreferences>("get_preferences"),
  updatePreferences: (preferences: OrionPreferences) =>
    invoke<OrionPreferences>("update_preferences", { preferences }),

  setSnooze: (minutes: number) => invoke<AppStateSnapshot>("set_snooze", { minutes }),
  clearSnooze: () => invoke<AppStateSnapshot>("clear_snooze"),
  toggleScreenAwareness: () => invoke<AppStateSnapshot>("toggle_screen_awareness"),
  toggleVoiceListening: () => invoke<AppStateSnapshot>("toggle_voice_listening"),
  toggleAutoPrivacy: () => invoke<AppStateSnapshot>("toggle_auto_privacy"),
  toggleAiCursor: () => invoke<AppStateSnapshot>("toggle_ai_cursor"),
  toggleOsAgent: () => invoke<AppStateSnapshot>("toggle_os_agent"),
  setAgentMode: (mode: AgentMode) => invoke<AppStateSnapshot>("set_agent_mode", { mode }),
  setOmegaMode: (enabled: boolean) => invoke<AppStateSnapshot>("set_omega_mode", { enabled }),
  emergencyStopAll: () => invoke<AppStateSnapshot>("emergency_stop_all"),
  getNowPlaying: () => invoke<NowPlayingSnapshot>("get_now_playing"),
  getSongLyrics: (artist?: string | null, title?: string | null) =>
    invoke<LyricsResult>("get_song_lyrics", {
      artist: artist ?? null,
      title: title ?? null,
    }),
  getWeatherWidget: (city?: string | null) =>
    invoke<WeatherSnapshot>("get_weather_widget", { city: city ?? null }),
  triggerMediaControl: (command: string) =>
    invoke<string>("trigger_media_control", { command }),
  runQuickSystemOp: (op: string, value?: string | null) =>
    invoke<string>("run_quick_system_op", { op, value: value ?? null }),
  setVoiceModeQuick: (mode: VoiceMode, enabled: boolean) =>
    invoke<AppStateSnapshot>("set_voice_mode_quick", { mode, enabled }),
  executeAgentAction: (action: Record<string, unknown>) =>
    invoke<AgentActionResultEvent>("execute_agent_action", { action }),
  listActionLogs: (query?: string, limit?: number) =>
    invoke<ActionAuditRow[]>("list_action_logs", { query: query ?? null, limit: limit ?? null }),
  clearActionLogs: () => invoke<void>("clear_action_logs"),
  listMemories: () => invoke<UserMemoryRow[]>("list_memories"),
  addMemory: (content: string) => invoke<UserMemoryRow>("add_memory", { content }),
  deleteMemory: (id: string) => invoke<void>("delete_memory", { id }),
  getCursorState: () => invoke<CursorUpdateEvent>("get_cursor_state"),
  getCursorsSnapshot: () => invoke<CursorAgent[]>("get_cursors_snapshot"),
  setMaxAiCursors: (count: number) =>
    invoke<AppStateSnapshot>("set_max_ai_cursors", { count }),
  clearExtraCursors: () => invoke<void>("clear_extra_cursors"),
  demoCursorSwarm: (count?: number) =>
    invoke<void>("demo_cursor_swarm", { count: count ?? null }),
  moveAiCursor: (x: number, y: number, mode: CursorMode, hint?: string | null) =>
    invoke<CursorUpdateEvent>("move_ai_cursor", { x, y, mode, hint: hint ?? null }),
  demoAiCursor: () => invoke<void>("demo_ai_cursor"),
  getSystemSpecs: () => invoke<SystemSpecsSnapshot>("get_system_specs"),
  discoverLocalAi: () => invoke<LocalAiDiscoveryReport>("discover_local_ai"),
  activateDiscoveredLocalAi: (args: {
    providerId: string;
    label: string;
    baseUrl: string;
    model: string;
  }) => invoke<AppStateSnapshot>("activate_discovered_local_ai", args),
  setStatusDotExpanded: (expanded: boolean) =>
    invoke<void>("set_status_dot_expanded", { expanded }),
  allowScreenTemporarily: (minutes: number) =>
    invoke<AppStateSnapshot>("allow_screen_temporarily", { minutes }),

  closeHelloWindow: () => invoke<void>("close_hello_window"),
  openOnboardingWindow: () => invoke<void>("open_onboarding_window"),
  closeOnboardingWindow: () => invoke<void>("close_onboarding_window"),
  completeOnboarding: () => invoke<void>("complete_onboarding"),

  togglePillWindow: () => invoke<void>("toggle_pill_window"),
  showPillWindow: () => invoke<void>("show_pill_window"),
  hidePillWindow: () => invoke<void>("hide_pill_window"),
  setPillHeight: (height: number) => invoke<void>("set_pill_height", { height }),
  openSettingsWindow: () => invoke<void>("open_settings_window"),
  closeSettingsWindow: () => invoke<void>("close_settings_window"),

  startVoiceRecording: () => invoke<void>("start_voice_recording"),
  cancelVoiceRecording: () => invoke<void>("cancel_voice_recording"),
  stopVoiceRecordingAndTranscribe: () =>
    invoke<string>("stop_voice_recording_and_transcribe"),

  dismissProactiveToast: () => invoke<void>("dismiss_proactive_toast"),
  acceptProactiveOffer: (contextPrompt: string) =>
    invoke<void>("accept_proactive_offer", { contextPrompt }),
  triggerTestProactiveToast: () => invoke<void>("trigger_test_proactive_toast"),
  previewPiiRedaction: (text: string) =>
    invoke<RedactionReport>("preview_pii_redaction", { text }),
  previewScreenForAi: () => invoke<ScreenPreviewResult>("preview_screen_for_ai"),

  listProviderConfigs: () => invoke<ProviderConfig[]>("list_provider_configs"),
  saveProviderConfig: (config: {
    id: string;
    label: string;
    kind: ProviderKind;
    base_url: string;
    model: string;
    fast_model?: string | null;
  }) => invoke<ProviderConfig[]>("save_provider_config", { config }),
  deleteProviderConfig: (providerId: string) =>
    invoke<ProviderConfig[]>("delete_provider_config", { providerId }),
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

  listConversations: (limit?: number) =>
    invoke<ConversationSummary[]>("list_conversations", { limit: limit ?? null }),
  getConversationMessages: (conversationId: string, limit?: number) =>
    invoke<StoredMessage[]>("get_conversation_messages", {
      conversationId,
      limit: limit ?? null,
    }),
  createConversation: (title?: string) =>
    invoke<ConversationSummary>("create_conversation", { title: title ?? null }),
  deleteConversation: (conversationId: string) =>
    invoke<void>("delete_conversation", { conversationId }),
  clearChatHistory: () => invoke<void>("clear_chat_history"),
  getDailyUsage: () => invoke<DailyUsageRow[]>("get_daily_usage"),

  sendChatMessage: (payload: ChatRequestPayload) =>
    invoke<ChatDispatchResult>("send_chat_message", { payload }),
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

export function onCursorsBatch(
  handler: (agents: CursorAgent[]) => void,
): Promise<UnlistenFn> {
  return listen<CursorAgent[]>(ORION_EVENTS.CURSORS_BATCH, (e) => handler(e.payload));
}

export function onPreferencesUpdated(
  handler: (prefs: OrionPreferences) => void,
): Promise<UnlistenFn> {
  return listen<OrionPreferences>(ORION_EVENTS.PREFERENCES_UPDATED, (e) => handler(e.payload));
}

export function onProactiveOffer(
  handler: (offer: ProactiveOfferEvent) => void,
): Promise<UnlistenFn> {
  return listen<ProactiveOfferEvent>(ORION_EVENTS.PROACTIVE_OFFER, (e) => handler(e.payload));
}

export function onPillPrefill(handler: (prompt: string) => void): Promise<UnlistenFn> {
  return listen<string>(ORION_EVENTS.PILL_PREFILL, (e) => handler(e.payload));
}

export function onVoiceTranscript(handler: (transcript: string) => void): Promise<UnlistenFn> {
  return listen<string>(ORION_EVENTS.VOICE_TRANSCRIPT, (e) => handler(e.payload));
}

export function onAgentAction(
  handler: (event: AgentActionResultEvent) => void,
): Promise<UnlistenFn> {
  return listen<AgentActionResultEvent>(ORION_EVENTS.AGENT_ACTION, (e) => handler(e.payload));
}

export function onAgentConfirm(
  handler: (event: AgentConfirmEvent) => void,
): Promise<UnlistenFn> {
  return listen<AgentConfirmEvent>(ORION_EVENTS.AGENT_CONFIRM, (e) => handler(e.payload));
}

export function onAgentPlan(
  handler: (event: AgentPlanEvent) => void,
): Promise<UnlistenFn> {
  return listen<AgentPlanEvent>(ORION_EVENTS.AGENT_PLAN, (e) => handler(e.payload));
}

export function onTakeoverBorder(handler: (active: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>(ORION_EVENTS.TAKEOVER_BORDER, (e) => handler(e.payload));
}
