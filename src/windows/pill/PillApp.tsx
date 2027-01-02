import {
  useEffect,
  useRef,
  useState,
  type ClipboardEvent,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import {
  onAgentAction,
  onAgentConfirm,
  onAgentPlan,
  onAiChunk,
  onPillPrefill,
  onPreferencesUpdated,
  onStatusChanged,
  onVoiceTranscript,
  orionIpc,
  type AgentActionResultEvent,
  type AgentConfirmEvent,
  type AgentMode,
  type AgentPlanEvent,
  type AppStateSnapshot,
  type Attachment,
  type ConversationSummary,
  type LiveTelemetrySnapshot,
  type StoredMessage,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";
import { MarkdownView } from "./MarkdownView";
import { speakText, stopSpeaking } from "./tts";

const MAX_ATTACHMENT_BYTES = 8 * 1024 * 1024;
const MAX_DOM_MESSAGES = 16;

function stripOrionActions(raw: string): string {
  return raw
    .replace(/<orion_action>[\s\S]*?<\/orion_action>/g, "")
    .replace(/<orion_action>[\s\S]*$/g, "")
    .replace(/<orion_done\s*\/?>/gi, "")
    .replace(/<orion_continue\s*\/?>/gi, "")
    .trim();
}

function fileToAttachment(file: File): Promise<Attachment> {
  return new Promise((resolve, reject) => {
    if (file.size > MAX_ATTACHMENT_BYTES) {
      reject(new Error(`File '${file.name}' melebihi batas 8 MB.`));
      return;
    }
    const reader = new FileReader();
    reader.onerror = () => reject(new Error(`Gagal membaca '${file.name}'.`));
    reader.onload = () => {
      const result = String(reader.result ?? "");
      const comma = result.indexOf(",");
      const base64 = comma >= 0 ? result.slice(comma + 1) : result;
      resolve({
        mime_type: file.type || "application/octet-stream",
        data_base64: base64,
        file_name: file.name || "pasted-image.png",
      });
    };
    reader.readAsDataURL(file);
  });
}

export function PillApp() {
  const [input, setInput] = useState("");
  const [conversationId, setConversationId] = useState<string | null>(null);
  const [messages, setMessages] = useState<StoredMessage[]>([]);
  const [streamingText, setStreamingText] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copiedLast, setCopiedLast] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [attachScreen, setAttachScreen] = useState(true);
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [conversations, setConversations] = useState<ConversationSummary[]>([]);
  const [recording, setRecording] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [appState, setAppState] = useState<AppStateSnapshot | null>(null);
  const [telemetry, setTelemetry] = useState<LiveTelemetrySnapshot | null>(null);
  const [agentActions, setAgentActions] = useState<AgentActionResultEvent[]>([]);
  const [agentPlan, setAgentPlan] = useState<AgentPlanEvent | null>(null);
  const [pendingConfirm, setPendingConfirm] = useState<AgentConfirmEvent | null>(null);
  const [voiceMode, setVoiceMode] = useState<"push_to_talk" | "wake_word" | "full_mic">("push_to_talk");

  const activeReqRef = useRef<string | null>(null);
  const streamingBufferRef = useRef("");
  const historyOpenRef = useRef(false);
  historyOpenRef.current = historyOpen;
  const autoSpeakRef = useRef(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const syncStateAndTelemetry = () => {
      void orionIpc
        .getAppState()
        .then((s) => {
          setAppState(s);
          applyTheme(s.theme);
        })
        .catch(() => {});
      void orionIpc
        .getLiveTelemetry()
        .then((t) => setTelemetry(t))
        .catch(() => {});
    };

    syncStateAndTelemetry();
    window.addEventListener("focus", syncStateAndTelemetry);

    void orionIpc
      .getPreferences()
      .then((p) => {
        autoSpeakRef.current = p.auto_speak_tts;
        setVoiceMode(p.voice_mode);
      })
      .catch(() => {});

    let unlistenChunk: (() => void) | undefined;
    let unlistenStatus: (() => void) | undefined;
    let unlistenPrefs: (() => void) | undefined;
    let unlistenPrefill: (() => void) | undefined;
    let unlistenAgent: (() => void) | undefined;
    let unlistenPlan: (() => void) | undefined;
    let unlistenConfirm: (() => void) | undefined;

    void onAiChunk((chunk) => {
      if (
        activeReqRef.current &&
        activeReqRef.current !== "pending" &&
        chunk.request_id !== activeReqRef.current
      ) {
        return;
      }
      if (activeReqRef.current === "pending") {
        activeReqRef.current = chunk.request_id;
      }
      if (chunk.error) {
        setError(chunk.error);
        setStreaming(false);
        streamingBufferRef.current = "";
        setStreamingText("");
        return;
      }
      if (chunk.delta) {
        streamingBufferRef.current += chunk.delta;
        setStreamingText(streamingBufferRef.current);
      }
      if (chunk.done) {
        const finalContent = streamingBufferRef.current;
        streamingBufferRef.current = "";
        setStreamingText("");
        setStreaming(false);
        activeReqRef.current = null;
        if (finalContent.trim().length > 0) {
          setMessages((prev) =>
            [
              ...prev,
              {
                id: `assistant-${chunk.request_id}`,
                conversation_id: chunk.conversation_id,
                role: "assistant" as const,
                content: finalContent,
                attachment_names: [],
                provider_id: null,
                created_at_unix: Math.floor(Date.now() / 1000),
              },
            ].slice(-MAX_DOM_MESSAGES),
          );
          if (autoSpeakRef.current) {
            setSpeaking(true);
            const ok = speakText(stripOrionActions(finalContent), () => setSpeaking(false));
            if (!ok) setSpeaking(false);
          }
        }
      }
    }).then((fn) => {
      unlistenChunk = fn;
    });

    void onStatusChanged((ev) => {
      setAppState((prev) =>
        prev
          ? {
              ...prev,
              status: ev.status,
              last_error: ev.last_error,
              auto_privacy_protect: ev.auto_privacy_protect,
              screen_awareness_enabled: ev.screen_awareness_enabled,
              voice_listening_enabled: ev.voice_listening_enabled,
              ai_cursor_enabled: ev.ai_cursor_enabled,
            }
          : prev,
      );
    }).then((fn) => {
      unlistenStatus = fn;
    });

    void onPreferencesUpdated((prefs) => {
      applyTheme(prefs.theme);
      autoSpeakRef.current = prefs.auto_speak_tts;
      setVoiceMode(prefs.voice_mode);
      setAppState((prev) =>
        prev
          ? {
              ...prev,
              theme: prefs.theme,
              active_provider_id: prefs.active_provider_id,
              shortcut: prefs.shortcut,
              voice_listening_enabled: prefs.voice_listening_enabled,
              os_agent_enabled: prefs.os_agent_enabled,
              proactive_cursor_enabled: prefs.proactive_cursor_enabled,
              agent_mode: prefs.agent_mode,
              full_access_mode: prefs.full_access_mode,
              confirm_dangerous_actions: prefs.confirm_dangerous_actions,
              max_ai_cursors: prefs.max_ai_cursors,
              autonomous_loop_enabled: prefs.autonomous_loop_enabled,
              max_agent_steps: prefs.max_agent_steps,
            }
          : prev,
      );
    }).then((fn) => {
      unlistenPrefs = fn;
    });

    void onAgentAction((ev) => {
      setAgentActions((prev) => [...prev.slice(-11), ev]);
    }).then((fn) => {
      unlistenAgent = fn;
    });

    void onAgentConfirm((ev) => {
      setPendingConfirm(ev);
    }).then((fn) => {
      unlistenConfirm = fn;
    });

    void onAgentPlan((ev) => {
      setAgentPlan(ev);
    }).then((fn) => {
      unlistenPlan = fn;
    });

    void onPillPrefill((prompt) => {
      setHistoryOpen(false);
      setError(null);
      setInput(prompt);
      window.setTimeout(() => inputRef.current?.focus(), 40);
    }).then((fn) => {
      unlistenPrefill = fn;
    });

    const onKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") {
        if (historyOpenRef.current) {
          setHistoryOpen(false);
        } else {
          void orionIpc.hidePillWindow();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("focus", syncStateAndTelemetry);
      unlistenChunk?.();
      unlistenStatus?.();
      unlistenPrefs?.();
      unlistenPrefill?.();
      unlistenAgent?.();
      unlistenPlan?.();
      unlistenConfirm?.();
    };
  }, []);

  useEffect(() => {
    if (scrollRef.current && (streaming || messages.length > 0 || agentPlan || error || pendingConfirm)) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [streamingText, messages.length, streaming, agentPlan, agentActions.length, error, pendingConfirm]);

  useEffect(() => {
    const hasPanel = Boolean(
      historyOpen || messages.length > 0 || streamingText || error || streaming || agentPlan,
    );
    const hasChips = attachments.length > 0;
    const targetHeight = hasPanel ? 580 : hasChips ? 138 : 78;
    void orionIpc.setPillHeight(targetHeight);
  }, [historyOpen, messages.length, streamingText, error, streaming, attachments.length, agentPlan]);

  async function refreshConversations() {
    try {
      const list = await orionIpc.listConversations(25);
      setConversations(list);
    } catch {
      // Non-fatal if DB empty/unavailable.
    }
  }

  async function toggleHistory() {
    const next = !historyOpen;
    setHistoryOpen(next);
    if (next) await refreshConversations();
  }

  async function selectConversation(id: string) {
    setError(null);
    setStreaming(false);
    setStreamingText("");
    streamingBufferRef.current = "";
    activeReqRef.current = null;
    try {
      const rows = await orionIpc.getConversationMessages(id, MAX_DOM_MESSAGES);
      setConversationId(id);
      setMessages(rows);
      setHistoryOpen(false);
      inputRef.current?.focus();
    } catch (err) {
      setError(String(err));
    }
  }

  async function removeConversation(id: string) {
    try {
      await orionIpc.deleteConversation(id);
      if (conversationId === id) {
        setConversationId(null);
        setMessages([]);
      }
      await refreshConversations();
    } catch (err) {
      setError(String(err));
    }
  }

  async function ingestFiles(fileList: FileList | File[] | null) {
    if (!fileList) return;
    const items = Array.from(fileList);
    if (items.length === 0) return;
    setError(null);
    const added: Attachment[] = [];
    for (const file of items) {
      try {
        added.push(await fileToAttachment(file));
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      }
    }
    if (added.length > 0) {
      setAttachments((prev) => [...prev, ...added].slice(0, 4));
    }
  }

  function handlePaste(e: ClipboardEvent<HTMLTextAreaElement>) {
    const files: File[] = [];
    for (const item of Array.from(e.clipboardData.items)) {
      if (item.kind === "file") {
        const f = item.getAsFile();
        if (f) files.push(f);
      }
    }
    if (files.length > 0) {
      e.preventDefault();
      void ingestFiles(files);
    }
  }

  function handleDragOver(e: DragEvent) {
    e.preventDefault();
    if (!dragging) setDragging(true);
  }

  function handleDragLeave(e: DragEvent) {
    e.preventDefault();
    if (e.currentTarget === e.target) setDragging(false);
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    setDragging(false);
    void ingestFiles(e.dataTransfer.files);
  }

  async function dispatchPromptText(explicitText?: string) {
    const trimmed = (explicitText ?? input).trim();
    const useAttachments = explicitText === undefined ? attachments : [];
    if ((!trimmed && useAttachments.length === 0) || streaming) return;

    const promptText = trimmed || "Tolong jelaskan isi lampiran ini secara singkat.";
    const sentAttachmentNames = useAttachments.map((a) => a.file_name ?? a.mime_type);
    const optimisticUserMsg: StoredMessage = {
      id: `user-${Date.now()}`,
      conversation_id: conversationId ?? "pending",
      role: "user",
      content: promptText,
      attachment_names: sentAttachmentNames,
      provider_id: appState?.active_provider_id ?? null,
      created_at_unix: Math.floor(Date.now() / 1000),
    };

    setHistoryOpen(false);
    setError(null);
    setAgentActions([]);
    setAgentPlan(null);
    setPendingConfirm(null);
    setCopiedLast(false);
    activeReqRef.current = "pending";
    streamingBufferRef.current = "";
    setStreamingText("");
    setStreaming(true);
    setMessages((prev) => [...prev, optimisticUserMsg].slice(-MAX_DOM_MESSAGES));

    try {
      const dispatch = await orionIpc.sendChatMessage({
        user_message: promptText,
        conversation_id: conversationId,
        attach_screen_context: attachScreen,
        dropped_files: useAttachments,
      });
      activeReqRef.current = dispatch.request_id;
      setConversationId(dispatch.conversation_id);
      setInput("");
      if (explicitText === undefined) {
        setAttachments([]);
      }
    } catch (err) {
      activeReqRef.current = null;
      setError(typeof err === "string" ? err : "Gagal mengirim pesan.");
      setStreaming(false);
    }
  }

  async function submitPrompt(e?: FormEvent) {
    e?.preventDefault();
    await dispatchPromptText();
  }

  function handleKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void submitPrompt();
    }
  }

  async function handleStop() {
    activeReqRef.current = null;
    streamingBufferRef.current = "";
    setStreamingText("");
    setStreaming(false);
    setPendingConfirm(null);
    await orionIpc.cancelActiveChat();
  }

  async function handleVoiceClick() {
    if (transcribing || streaming) return;
    setError(null);

    if (!recording) {
      try {
        await orionIpc.startVoiceRecording();
        setRecording(true);
      } catch (err) {
        setError(typeof err === "string" ? err : String(err));
      }
      return;
    }

    setRecording(false);
    setTranscribing(true);
    try {
      const text = await orionIpc.stopVoiceRecordingAndTranscribe();
      const combined = input.trim() ? `${input.trim()} ${text}` : text;
      setTranscribing(false);
      if (combined.trim()) {
        await dispatchPromptText(combined.trim());
      } else {
        inputRef.current?.focus();
      }
      return;
    } catch (err) {
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setTranscribing(false);
    }
  }

  // Native Rust `cpal` Continuous Voice Engine listener: receives auto-endpointed
  // transcripts from `Full Mic On` or `Hey Orion` and dispatches them immediately!
  const dispatchRef = useRef(dispatchPromptText);
  dispatchRef.current = dispatchPromptText;

  useEffect(() => {
    let unlistenVoice: (() => void) | undefined;
    void onVoiceTranscript((transcript) => {
      const clean = transcript.trim();
      if (clean) {
        void dispatchRef.current(clean);
      }
    }).then((fn) => {
      unlistenVoice = fn;
    });
    return () => {
      unlistenVoice?.();
    };
  }, []);

  const continuousVoiceActive =
    Boolean(appState?.voice_listening_enabled) &&
    (voiceMode === "full_mic" || voiceMode === "wake_word") &&
    appState?.status !== "snooze";

  const lastAssistant = [...messages].reverse().find((m) => m.role === "assistant")?.content;

  async function handleCopyLast() {
    const raw = streamingText || lastAssistant;
    if (!raw) return;
    const text = stripOrionActions(raw);
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopiedLast(true);
      window.setTimeout(() => setCopiedLast(false), 1400);
    } catch {
      // Ignore clipboard failures in restricted environments.
    }
  }

  function handleSpeakToggle() {
    if (speaking) {
      stopSpeaking();
      setSpeaking(false);
      return;
    }
    const raw = streamingText || lastAssistant;
    if (!raw) return;
    const text = stripOrionActions(raw);
    if (!text) return;
    setSpeaking(true);
    const ok = speakText(text, () => setSpeaking(false));
    if (!ok) setSpeaking(false);
  }

  function handleNewChat() {
    stopSpeaking();
    setSpeaking(false);
    if (streaming) void handleStop();
    activeReqRef.current = null;
    streamingBufferRef.current = "";
    setConversationId(null);
    setMessages([]);
    setStreamingText("");
    setError(null);
    setAgentActions([]);
    setAgentPlan(null);
    setPendingConfirm(null);
    setAttachments([]);
    setHistoryOpen(false);
    setStreaming(false);
    inputRef.current?.focus();
  }

  const orbStyle =
    appState?.status === "offline"
      ? { background: "var(--ui-danger)", boxShadow: "0 0 12px var(--ui-danger)" }
      : appState?.status === "snooze" || appState?.status === "privacy_paused"
        ? { background: "var(--status-paused)" }
        : streaming || appState?.status === "thinking" || appState?.status === "listening"
          ? {
              background: "var(--ui-accent-grad)",
              boxShadow: "0 0 14px rgba(245, 158, 11, 0.72)",
            }
          : undefined;

  const showPanel = Boolean(
    historyOpen || messages.length > 0 || streamingText || error || streaming || agentPlan,
  );

  return (
    <div
      className="flex flex-col gap-2 p-2 h-screen w-screen box-border overflow-hidden"
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      <form
        onSubmit={submitPrompt}
        className="orion-glass flex items-center gap-2 px-3 h-[58px] shrink-0 transition-[background-color,border-color,box-shadow]"
        style={{
          borderRadius: "var(--radius-pill)",
          borderColor: dragging
            ? "var(--orion-accent)"
            : appState?.agent_mode === "takeover" && appState?.full_access_mode
              ? "rgba(245, 158, 11, 0.42)"
              : undefined,
          boxShadow: dragging
            ? "0 0 0 2px var(--ui-accent-soft), 0 0 24px rgba(56, 189, 248, 0.34)"
            : undefined,
        }}
      >
        <div
          data-tauri-drag-region
          className="flex items-center justify-center w-4 h-7 shrink-0 cursor-grab active:cursor-grabbing opacity-40 hover:opacity-85 transition-opacity"
          title="Geser Command Center Orion"
        >
          <svg width="10" height="14" viewBox="0 0 10 14" fill="currentColor" style={{ pointerEvents: "none" }}>
            <circle cx="2.5" cy="2.5" r="1.1" />
            <circle cx="7.5" cy="2.5" r="1.1" />
            <circle cx="2.5" cy="7" r="1.1" />
            <circle cx="7.5" cy="7" r="1.1" />
            <circle cx="2.5" cy="11.5" r="1.1" />
            <circle cx="7.5" cy="11.5" r="1.1" />
          </svg>
        </div>

        <div
          className={`w-3 h-3 rounded-full shrink-0 transition-transform ${
            !orbStyle ? "orion-orb" : ""
          } ${
            streaming || appState?.status === "thinking" || appState?.status === "listening"
              ? "animate-pulse scale-110"
              : ""
          }`}
          style={orbStyle}
          title={`Provider: ${telemetry?.active_provider_label ?? appState?.active_provider_id ?? "gemini"} (${telemetry?.active_model ?? ""})`}
        />

        <button
          type="button"
          onClick={() =>
            void orionIpc.toggleOsAgent().then((s) => setAppState(s)).catch(() => {})
          }
          className={`orion-icon-btn ${appState?.os_agent_enabled !== false ? "orion-icon-btn-active" : ""}`}
          title={
            appState?.os_agent_enabled !== false
              ? "OS Desktop Agent: ON (Orion bisa kontrol window, browser, mouse, keyboard & file)"
              : "OS Desktop Agent: OFF (hanya chat)"
          }
          aria-label="Toggle OS Desktop Agent"
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <polyline points="4 17 10 11 4 5" />
            <line x1="12" y1="19" x2="20" y2="19" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => setAttachScreen((v) => !v)}
          className={`orion-icon-btn ${attachScreen ? "orion-icon-btn-active" : ""}`}
          title={
            attachScreen
              ? "Screen Context: ON (menyertakan konteks layar saat bertanya)"
              : "Screen Context: OFF"
          }
          aria-label="Toggle screen context"
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7-10-7-10-7Z" />
            <circle cx="12" cy="12" r="3" />
          </svg>
        </button>

        <textarea
          ref={inputRef}
          rows={1}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={handleKeyDown}
          onPaste={handlePaste}
          placeholder={
            dragging
              ? "Lepaskan file/gambar di sini…"
              : "Tanya Orion atau beri perintah…"
          }
          className="orion-pill-input flex-1 min-w-0 bg-transparent outline-none resize-none text-[13.5px] leading-6 overflow-x-hidden whitespace-nowrap"
          style={{ color: "var(--orion-text-primary)" }}
          autoFocus
        />

        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept="image/*,.pdf,.txt,.md,.rs,.ts,.tsx,.js,.jsx,.json,.toml,.yaml,.yml,.py,.css,.html,.sql,.csv,.sh,.ps1"
          className="hidden"
          onChange={(e) => {
            void ingestFiles(e.target.files);
            e.target.value = "";
          }}
        />

        <button
          type="button"
          onClick={() => void toggleHistory()}
          className={`orion-icon-btn ${historyOpen ? "orion-icon-btn-active" : ""}`}
          title="Riwayat chat lokal (SQLite)"
          aria-label="Toggle history"
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
            <path d="M3 3v5h5" />
            <path d="M12 7v5l3 2" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => fileInputRef.current?.click()}
          className="orion-icon-btn"
          title="Lampirkan file / gambar"
          aria-label="Attach file"
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
          </svg>
        </button>

        <button
          type="button"
          onClick={() => void handleVoiceClick()}
          disabled={transcribing}
          className={`orion-icon-btn ${
            recording
              ? "orion-icon-btn-danger animate-pulse"
              : transcribing
                ? "orion-icon-btn-active animate-pulse"
                : ""
          }`}
          title={
            recording
              ? "Klik lagi untuk berhenti & transkrip (hard-mute)"
              : transcribing
                ? "Mentranskripsi suara (ID/EN/ZH/TL)…"
                : "Push-to-Talk Suara (ID / EN / ZH / TL)"
          }
          aria-label="Push-to-talk voice"
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <rect x="9" y="2" width="6" height="12" rx="3" />
            <path d="M5 10v2a7 7 0 0 0 14 0v-2" />
            <line x1="12" y1="19" x2="12" y2="22" />
          </svg>
        </button>

        {streaming ? (
          <button
            type="button"
            onClick={() => void handleStop()}
            className="orion-btn orion-btn-danger !py-1 !px-2.5 !rounded-full !text-[11px]"
          >
            Stop
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void orionIpc.openSettingsWindow()}
            className="orion-icon-btn"
            title="Settings"
            aria-label="Open settings"
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
            </svg>
          </button>
        )}
      </form>

      {attachments.length > 0 && (
        <div className="flex flex-wrap gap-1.5 px-2">
          {attachments.map((att, idx) => {
            const isImage = att.mime_type.startsWith("image/");
            return (
              <span
                key={`${att.file_name}-${idx}`}
                className="orion-glass inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[11px]"
                style={{ color: "var(--orion-text-primary)" }}
              >
                {isImage && (
                  <img
                    src={`data:${att.mime_type};base64,${att.data_base64}`}
                    alt={att.file_name ?? "preview"}
                    className="w-6 h-6 rounded-md object-cover border"
                    style={{ borderColor: "var(--ui-border-strong)" }}
                  />
                )}
                <span className="max-w-[150px] truncate">{att.file_name ?? att.mime_type}</span>
                <button
                  type="button"
                  onClick={() =>
                    setAttachments((prev) => prev.filter((_, i) => i !== idx))
                  }
                  className="orion-muted hover:opacity-100 leading-none px-0.5 bg-transparent border-0 cursor-pointer"
                  aria-label="Hapus lampiran"
                >
                  ×
                </button>
              </span>
            );
          })}
        </div>
      )}

      {showPanel && (
        <section
          className="orion-glass flex flex-col overflow-hidden flex-1"
          style={{ borderRadius: "var(--radius-pill-expanded)", maxHeight: "502px" }}
        >
          {historyOpen ? (
            <div className="orion-scroll flex-1 overflow-y-auto p-3 flex flex-col gap-1.5">
              <div className="flex items-center justify-between px-1 pb-1.5 text-[11px] orion-muted">
                <span>Riwayat Lokal (SQLite — tanpa menyimpan gambar)</span>
                <button
                  type="button"
                  onClick={handleNewChat}
                  className="orion-btn orion-btn-soft !py-0.5 !px-2 !text-[10.5px]"
                >
                  + Chat Baru
                </button>
              </div>
              {conversations.length === 0 ? (
                <p className="text-xs orion-muted px-1 py-6 text-center m-0">
                  Belum ada riwayat percakapan.
                </p>
              ) : (
                conversations.map((c) => {
                  const active = c.id === conversationId;
                  return (
                    <div
                      key={c.id}
                      className={`flex items-center gap-2 px-3 py-2 rounded-xl border transition-colors ${
                        active ? "orion-chip-active" : "orion-card"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => void selectConversation(c.id)}
                        className="flex-1 text-left bg-transparent border-0 p-0 cursor-pointer min-w-0"
                      >
                        <div
                          className="text-[12.5px] font-medium truncate"
                          style={{ color: "var(--orion-text-primary)" }}
                        >
                          {c.title}
                        </div>
                        <div className="text-[10.5px] orion-muted">
                          {c.message_count} pesan
                        </div>
                      </button>
                      <button
                        type="button"
                        onClick={() => void removeConversation(c.id)}
                        className="orion-icon-btn !w-6 !h-6"
                        title="Hapus percakapan"
                        aria-label="Hapus percakapan"
                      >
                        ×
                      </button>
                    </div>
                  );
                })
              )}
            </div>
          ) : (
            <div
              ref={scrollRef}
              className="orion-scroll flex-1 overflow-y-auto px-4 py-3 flex flex-col gap-3"
            >
              {messages.map((msg) => (
                <div
                  key={msg.id}
                  className={
                    msg.role === "user"
                      ? "self-end max-w-[88%] px-3.5 py-2 rounded-2xl rounded-tr-sm text-[12.5px] border"
                      : "w-full px-3 py-2.5 rounded-xl border"
                  }
                  style={
                    msg.role === "user"
                      ? {
                          background: "var(--orion-surface-user)",
                          borderColor: "var(--ui-accent-border)",
                        }
                      : {
                          background: "var(--ui-card)",
                          borderColor: "var(--ui-border)",
                        }
                  }
                >
                  {msg.role === "user" ? (
                    <div className="flex flex-col gap-1 select-text">
                      <span className="whitespace-pre-wrap">{msg.content}</span>
                      {msg.attachment_names.length > 0 && (
                        <div className="flex flex-wrap gap-1 pt-0.5">
                          {msg.attachment_names.map((name, idx) => (
                            <span
                              key={`${name}-${idx}`}
                              className="inline-flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded-md border"
                              style={{
                                background: "var(--ui-input)",
                                borderColor: "var(--ui-border)",
                              }}
                            >
                              <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" className="shrink-0 opacity-75">
                                <path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
                              </svg>
                              <span>{name}</span>
                            </span>
                          ))}
                        </div>
                      )}
                    </div>
                  ) : (
                    <MarkdownView content={stripOrionActions(msg.content) || "Menjalankan aksi OS…"} />
                  )}
                </div>
              ))}

              {streaming && (
                <div
                  className="w-full px-3 py-2.5 rounded-xl border"
                  style={{
                    background: "var(--ui-card)",
                    borderColor: "var(--ui-accent-border)",
                  }}
                >
                  {streamingText ? (
                    <MarkdownView
                      content={stripOrionActions(streamingText) || "Menyiapkan aksi komputer…"}
                      streaming
                    />
                  ) : (
                    <span className="text-xs orion-muted inline-flex items-center gap-2">
                      <span className="w-2 h-2 rounded-full orion-orb animate-pulse" />
                      Orion sedang berpikir…
                    </span>
                  )}
                </div>
              )}

              {pendingConfirm && (
                <div
                  className="w-full px-3 py-2.5 rounded-xl border flex flex-col gap-2"
                  style={{
                    background: "var(--ui-warn-soft)",
                    borderColor: "var(--ui-warn-border)",
                    color: "var(--ui-warn-text)",
                  }}
                >
                  <div className="text-[11.5px] font-semibold inline-flex items-center gap-1.5">
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className="shrink-0">
                      <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" />
                      <path d="M12 9v4" />
                      <path d="M12 17h.01" />
                    </svg>
                    <span>Konfirmasi Aksi Berisiko: {pendingConfirm.label}</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => {
                        const act = pendingConfirm.action;
                        setPendingConfirm(null);
                        setError(null);
                        void orionIpc
                          .executeAgentAction(act)
                          .then((res) => {
                            setAgentPlan(null);
                            setAgentActions((prev) => [...prev.slice(-11), res]);
                          })
                          .catch((e) => setError(String(e)));
                      }}
                      className="orion-btn orion-btn-success !py-1 !px-2.5 !text-[11px]"
                    >
                      Izinkan
                    </button>
                    <button
                      type="button"
                      onClick={() => setPendingConfirm(null)}
                      className="orion-btn orion-btn-danger !py-1 !px-2.5 !text-[11px]"
                    >
                      Tolak
                    </button>
                  </div>
                </div>
              )}

              {agentPlan && (
                <div
                  className="w-full px-3 py-2.5 rounded-xl border flex flex-col gap-1.5"
                  style={{
                    background: "var(--ui-sidebar)",
                    borderColor:
                      agentPlan.state === "failed"
                        ? "var(--ui-danger-border)"
                        : agentPlan.state === "done"
                          ? "var(--ui-success-border)"
                          : "var(--ui-border-strong)",
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[10px] uppercase tracking-wider font-semibold orion-tertiary">
                      {agentPlan.title}
                    </span>
                    <span
                      className="text-[10px] font-semibold uppercase"
                      style={{
                        color:
                          agentPlan.state === "done"
                            ? "var(--ui-success-text)"
                            : agentPlan.state === "failed" || agentPlan.state === "stopped"
                              ? "var(--ui-danger-text)"
                              : "var(--ui-warn-text)",
                      }}
                    >
                      {agentPlan.state === "done"
                        ? "Selesai"
                        : agentPlan.state === "failed"
                          ? "Gagal"
                          : agentPlan.state === "stopped"
                            ? "Berhenti"
                            : "Berjalan"}
                    </span>
                  </div>
                  {agentPlan.steps.map((s) => {
                    const icon =
                      s.status === "done"
                        ? "✓"
                        : s.status === "failed"
                          ? "✗"
                          : s.status === "stopped"
                            ? "■"
                            : s.status === "verifying"
                              ? "◎"
                              : s.status === "running"
                                ? "●"
                                : s.status === "waiting_idle" || s.status === "waiting_approval"
                                  ? "◌"
                                  : "○";
                    const tone =
                      s.status === "done"
                        ? "var(--ui-success-text)"
                        : s.status === "failed" || s.status === "stopped"
                          ? "var(--ui-danger-text)"
                          : s.status === "waiting_idle" || s.status === "waiting_approval"
                            ? "var(--ui-warn-text)"
                            : "var(--orion-text-primary)";
                    return (
                      <div
                        key={`${agentPlan.request_id}-plan-${s.step}`}
                        className="flex items-start justify-between gap-2 text-[11px] leading-snug"
                        style={{ color: tone }}
                      >
                        <span>
                          {icon} {s.step}/{agentPlan.total} · {s.label}
                        </span>
                        {s.detail && (
                          <span
                            className="text-[10px] opacity-80 truncate max-w-[44%]"
                            title={s.detail}
                          >
                            {s.detail}
                          </span>
                        )}
                      </div>
                    );
                  })}
                  {agentPlan.summary && (
                    <div className="text-[10.5px] pt-1 border-t orion-divider opacity-90">
                      {agentPlan.summary}
                    </div>
                  )}
                </div>
              )}

              {agentActions.length > 0 && !agentPlan && (
                <div
                  className="w-full px-3 py-2.5 rounded-xl border flex flex-col gap-1.5"
                  style={{
                    background: "var(--ui-sidebar)",
                    borderColor: "var(--ui-border-strong)",
                  }}
                >
                  <div className="text-[10px] uppercase tracking-wider font-semibold orion-tertiary">
                    OS Desktop Agent · Eksekusi Langsung
                  </div>
                  {agentActions.map((act, i) => (
                    <div
                      key={`${act.request_id}-${act.step}-${i}`}
                      className="flex items-start justify-between gap-2 text-[11.5px] px-2.5 py-1.5 rounded-lg border"
                      style={{
                        background: act.ok ? "var(--ui-success-soft)" : "var(--ui-danger-soft)",
                        borderColor: act.ok ? "var(--ui-success-border)" : "var(--ui-danger-border)",
                        color: act.ok ? "var(--ui-success-text)" : "var(--ui-danger-text)",
                      }}
                    >
                      <span className="font-medium">
                        {act.ok ? "✓" : "✗"} {act.label}
                      </span>
                      <span className="text-[10.5px] opacity-85 truncate max-w-[46%]" title={act.output}>
                        {act.output}
                      </span>
                    </div>
                  ))}
                </div>
              )}

              {error && (
                <div
                  className="text-xs px-3 py-2 rounded-xl border flex items-start justify-between gap-2"
                  style={{
                    background: "var(--ui-danger-soft)",
                    borderColor: "var(--ui-danger-border)",
                    color: "var(--ui-danger-text)",
                  }}
                >
                  <span className="break-words min-w-0 flex-1">{error}</span>
                  {!streaming && messages.some((m) => m.role === "user") && (
                    <button
                      type="button"
                      onClick={() => {
                        const lastUser = [...messages].reverse().find((m) => m.role === "user");
                        if (lastUser) void dispatchPromptText(lastUser.content);
                      }}
                      className="orion-btn !py-0.5 !px-2 !text-[10.5px] shrink-0"
                    >
                      Coba Lagi
                    </button>
                  )}
                </div>
              )}
            </div>
          )}

          <div
            className="flex items-center justify-between gap-2 px-3 py-2 border-t text-[11px]"
            style={{
              borderColor: "var(--orion-glass-border)",
              background: "var(--ui-sidebar)",
            }}
          >
            <div className="flex items-center gap-1.5 min-w-0">
              <button
                type="button"
                onClick={handleNewChat}
                className="orion-btn orion-btn-ghost !py-1 !px-2 !text-[10.5px] shrink-0"
              >
                + New
              </button>
              <button
                type="button"
                onClick={() => void orionIpc.openSettingsWindow()}
                className="px-2 py-0.5 rounded-full text-[10px] font-medium border orion-muted cursor-pointer truncate max-w-[110px] hover:opacity-100"
                style={{
                  background: "var(--ui-card)",
                  borderColor: "var(--ui-border)",
                }}
                title={`Provider aktif: ${telemetry?.active_provider_label ?? appState?.active_provider_id ?? "orion"} · ${telemetry?.active_model ?? ""} (${telemetry?.failover_ready_count ?? 1} failover siap)`}
              >
                {appState?.active_provider_id ?? "orion"}
              </button>
              <div
                className="flex items-center p-0.5 rounded-lg border shrink-0"
                style={{
                  background: "var(--ui-input)",
                  borderColor: "var(--ui-border)",
                }}
              >
                {(["watch", "assist", "takeover"] as AgentMode[]).map((m) => {
                  const active = (appState?.agent_mode ?? "assist") === m;
                  return (
                    <button
                      key={m}
                      type="button"
                      onClick={() =>
                        void orionIpc.setAgentMode(m).then((s) => setAppState(s)).catch(() => {})
                      }
                      className="px-1.5 py-0.5 rounded-md text-[9.5px] uppercase tracking-wider font-semibold cursor-pointer border-0 transition-colors"
                      style={{
                        background: active
                          ? m === "takeover"
                            ? "var(--ui-warn-soft)"
                            : "var(--ui-accent-soft)"
                          : "transparent",
                        color: active
                          ? m === "takeover"
                            ? "var(--ui-warn-text)"
                            : "var(--ui-accent-text)"
                          : "var(--ui-text-tertiary)",
                      }}
                      title={
                        m === "watch"
                          ? "Watch: hanya lihat & saran"
                          : m === "assist"
                            ? "Assist: kerja aman & tunggu kamu idle 3 detik"
                            : "Takeover: kontrol penuh + border layar"
                      }
                    >
                      {m}
                    </button>
                  );
                })}
                <button
                  type="button"
                  onClick={() => {
                    const isOmega =
                      appState?.agent_mode === "takeover" &&
                      Boolean(appState?.full_access_mode) &&
                      !appState?.confirm_dangerous_actions;
                    void orionIpc
                      .setOmegaMode(!isOmega)
                      .then((s) => {
                        setAppState(s);
                        void orionIpc.getLiveTelemetry().then((t) => setTelemetry(t)).catch(() => {});
                      })
                      .catch(() => {});
                  }}
                  className={`px-2 py-0.5 rounded-md text-[9.5px] uppercase tracking-wider font-bold cursor-pointer border transition-all ml-0.5 ${
                    appState?.agent_mode === "takeover" &&
                    appState?.full_access_mode &&
                    !appState?.confirm_dangerous_actions
                      ? "orion-omega-active"
                      : ""
                  }`}
                  style={
                    appState?.agent_mode === "takeover" &&
                    appState?.full_access_mode &&
                    !appState?.confirm_dangerous_actions
                      ? undefined
                      : {
                          background: "transparent",
                          borderColor: "transparent",
                          color: "var(--ui-warn-text)",
                        }
                  }
                  title="ORION OMEGA (1-Klik): 39 Tool Penuh + Swarm 10 Agen Otonom + 18 Putaran (anti-brick & Ctrl+Alt+O tetap aktif)"
                >
                  OMEGA
                </button>
              </div>
              <button
                type="button"
                onClick={() =>
                  void orionIpc.emergencyStopAll().then((s) => setAppState(s)).catch(() => {})
                }
                className="px-2 py-0.5 rounded-md text-[9.5px] font-bold cursor-pointer border shrink-0"
                style={{
                  background: "var(--ui-danger-soft)",
                  borderColor: "var(--ui-danger-border)",
                  color: "var(--ui-danger-text)",
                }}
                title="Emergency Stop (Ctrl+Alt+O / Esc 2x)"
              >
                STOP
              </button>
              {continuousVoiceActive && (
                <span
                  className="px-1.5 py-0.5 rounded-full text-[9.5px] font-semibold border shrink-0"
                  style={{
                    background: "var(--ui-success-soft)",
                    borderColor: "var(--ui-success-border)",
                    color: "var(--ui-success-text)",
                  }}
                >
                  {voiceMode === "full_mic" ? "MIC" : "WAKE"}
                </span>
              )}
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              {telemetry && (
                <span
                  className="orion-mono text-[9.5px] px-1.5 py-0.5 rounded-md border orion-tertiary"
                  style={{
                    background: "var(--ui-input)",
                    borderColor: "var(--ui-border)",
                  }}
                  title={`CPU ${telemetry.cpu_pct}% · RAM ${telemetry.ram_used_gb}/${telemetry.ram_total_gb} GB (Sisa ${telemetry.ram_free_gb} GB) · ${telemetry.tool_count} tools · ${telemetry.memory_count} memori`}
                >
                  {Math.round(telemetry.cpu_pct)}% · {telemetry.ram_used_gb.toFixed(1)}G
                </span>
              )}
              {(streamingText || lastAssistant) && (
                <>
                  <button
                    type="button"
                    onClick={handleSpeakToggle}
                    className={`orion-btn !py-1 !px-2 !text-[11px] ${
                      speaking ? "orion-btn-soft" : ""
                    }`}
                    title={speaking ? "Stop suara" : "Bacakan jawaban (TTS 4 bahasa)"}
                    aria-label={speaking ? "Stop suara" : "Bacakan jawaban"}
                  >
                    {speaking ? (
                      <>
                        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className="shrink-0">
                          <path d="M11 5 6 9H2v6h4l5 4V5Z" />
                          <line x1="22" y1="9" x2="16" y2="15" />
                          <line x1="16" y1="9" x2="22" y2="15" />
                        </svg>
                        <span>Stop</span>
                      </>
                    ) : (
                      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className="shrink-0">
                        <path d="M11 5 6 9H2v6h4l5 4V5Z" />
                        <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
                        <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
                      </svg>
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleCopyLast()}
                    className={`orion-btn !py-1 !px-2.5 !text-[11px] ${
                      copiedLast ? "orion-btn-success" : ""
                    }`}
                  >
                    {copiedLast ? "Copied ✓" : "Copy"}
                  </button>
                </>
              )}
              <button
                type="button"
                onClick={() =>
                  historyOpen ? setHistoryOpen(false) : void orionIpc.hidePillWindow()
                }
                className="orion-btn orion-btn-ghost !py-1 !px-2 !text-[11px]"
              >
                Esc
              </button>
            </div>
          </div>
        </section>
      )}
    </div>
  );
}
