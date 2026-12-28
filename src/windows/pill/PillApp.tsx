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
  onAiChunk,
  onPillPrefill,
  onPreferencesUpdated,
  onStatusChanged,
  orionIpc,
  type AppStateSnapshot,
  type Attachment,
  type ConversationSummary,
  type StoredMessage,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";
import { MarkdownView } from "./MarkdownView";
import { speakText, stopSpeaking } from "./tts";

const MAX_ATTACHMENT_BYTES = 8 * 1024 * 1024; // 8 MB safety cap per dropped file
const MAX_DOM_MESSAGES = 16; // RAM-first cap honoring ARCHITECTURE.md §4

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

  const activeReqRef = useRef<string | null>(null);
  const streamingBufferRef = useRef("");
  const historyOpenRef = useRef(false);
  historyOpenRef.current = historyOpen;
  const autoSpeakRef = useRef(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    void orionIpc
      .getAppState()
      .then((s) => {
        setAppState(s);
        applyTheme(s.theme);
      })
      .catch(() => {});

    void orionIpc
      .getPreferences()
      .then((p) => {
        autoSpeakRef.current = p.auto_speak_tts;
      })
      .catch(() => {});

    let unlistenChunk: (() => void) | undefined;
    let unlistenStatus: (() => void) | undefined;
    let unlistenPrefs: (() => void) | undefined;
    let unlistenPrefill: (() => void) | undefined;

    void onAiChunk((chunk) => {
      if (activeReqRef.current && chunk.request_id !== activeReqRef.current) {
        return;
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
            const ok = speakText(finalContent, () => setSpeaking(false));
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
      setAppState((prev) =>
        prev
          ? {
              ...prev,
              theme: prefs.theme,
              active_provider_id: prefs.active_provider_id,
              shortcut: prefs.shortcut,
            }
          : prev,
      );
    }).then((fn) => {
      unlistenPrefs = fn;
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
      unlistenChunk?.();
      unlistenStatus?.();
      unlistenPrefs?.();
      unlistenPrefill?.();
    };
  }, []);

  useEffect(() => {
    if (scrollRef.current && (streaming || messages.length > 0)) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [streamingText, messages.length, streaming]);

  // Dynamically resize the Pill window so transparent empty space never blocks clicks.
  useEffect(() => {
    const hasPanel = Boolean(
      historyOpen || messages.length > 0 || streamingText || error || streaming,
    );
    const hasChips = attachments.length > 0;
    const targetHeight = hasPanel ? 540 : hasChips ? 136 : 76;
    void orionIpc.setPillHeight(targetHeight);
  }, [historyOpen, messages.length, streamingText, error, streaming, attachments.length]);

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
    if (next) {
      await refreshConversations();
    }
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

  async function submitPrompt(e?: FormEvent) {
    e?.preventDefault();
    const trimmed = input.trim();
    if ((!trimmed && attachments.length === 0) || streaming) return;

    const promptText = trimmed || "Tolong jelaskan isi lampiran ini secara singkat.";
    const sentAttachmentNames = attachments.map((a) => a.file_name ?? a.mime_type);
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
    setCopiedLast(false);
    streamingBufferRef.current = "";
    setStreamingText("");
    setStreaming(true);
    setMessages((prev) => [...prev, optimisticUserMsg].slice(-MAX_DOM_MESSAGES));

    try {
      const dispatch = await orionIpc.sendChatMessage({
        user_message: promptText,
        conversation_id: conversationId,
        attach_screen_context: attachScreen,
        dropped_files: attachments,
      });
      activeReqRef.current = dispatch.request_id;
      setConversationId(dispatch.conversation_id);
      setInput("");
      setAttachments([]);
    } catch (err) {
      setError(typeof err === "string" ? err : "Gagal mengirim pesan.");
      setStreaming(false);
    }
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
      setInput((prev) => (prev.trim() ? `${prev.trim()} ${text}` : text));
      inputRef.current?.focus();
    } catch (err) {
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setTranscribing(false);
    }
  }

  const lastAssistant = [...messages].reverse().find((m) => m.role === "assistant")?.content;

  async function handleCopyLast() {
    const text = streamingText || lastAssistant;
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
    const text = streamingText || lastAssistant;
    if (!text) return;
    setSpeaking(true);
    const ok = speakText(text, () => setSpeaking(false));
    if (!ok) setSpeaking(false);
  }

  function handleNewChat() {
    stopSpeaking();
    setSpeaking(false);
    if (streaming) {
      void handleStop();
    }
    activeReqRef.current = null;
    streamingBufferRef.current = "";
    setConversationId(null);
    setMessages([]);
    setStreamingText("");
    setError(null);
    setAttachments([]);
    setHistoryOpen(false);
    setStreaming(false);
    inputRef.current?.focus();
  }

  const orbColor =
    appState?.status === "offline"
      ? "bg-[#ff453a]"
      : appState?.status === "snooze" || appState?.status === "privacy_paused"
        ? "bg-[#636366]"
        : streaming || appState?.status === "thinking" || appState?.status === "listening"
          ? "bg-[#0a84ff] animate-pulse scale-110 shadow-[0_0_12px_rgba(10,132,255,0.9)]"
          : "bg-gradient-to-br from-[#64b5ff] to-[#b388ff]";

  const showPanel = Boolean(
    historyOpen || messages.length > 0 || streamingText || error || streaming,
  );

  return (
    <div
      className="flex flex-col gap-2 p-2 h-screen w-screen box-border"
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      <form
        onSubmit={submitPrompt}
        className={`orion-glass flex items-center gap-2 px-3.5 h-[54px] shrink-0 transition-all ${
          dragging
            ? "ring-2 ring-[#0a84ff] shadow-[0_0_24px_rgba(10,132,255,0.45)]"
            : ""
        }`}
        style={{ borderRadius: "var(--radius-pill)" }}
      >
        <div
          className={`w-3.5 h-3.5 rounded-full shrink-0 transition-all ${orbColor}`}
          title={`Provider: ${appState?.active_provider_id ?? "gemini"}`}
        />

        <button
          type="button"
          onClick={() => setAttachScreen((v) => !v)}
          className={`w-7 h-7 rounded-full flex items-center justify-center shrink-0 border transition-colors ${
            attachScreen
              ? "border-[#0a84ff]/50 bg-[#0a84ff]/20 text-[#3898ff]"
              : "border-transparent text-[var(--orion-text-secondary)] hover:bg-white/10"
          }`}
          title={
            attachScreen
              ? "Screen Context: ON (aktif penuh di Tahap 4)"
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
              : "Tanya Orion, geser file, atau paste screenshot…"
          }
          className="flex-1 bg-transparent outline-none resize-none text-[13.5px] leading-6 text-[var(--orion-text-primary)] placeholder:text-[var(--orion-text-secondary)]"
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
          className={`w-7 h-7 rounded-full flex items-center justify-center transition-colors shrink-0 ${
            historyOpen
              ? "bg-[#0a84ff]/25 text-[#3898ff]"
              : "text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] hover:bg-white/10"
          }`}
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
          className="w-7 h-7 rounded-full flex items-center justify-center text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] hover:bg-white/10 transition-colors shrink-0"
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
          className={`w-7 h-7 rounded-full flex items-center justify-center transition-colors shrink-0 ${
            recording
              ? "bg-[#ff453a]/30 text-[#ff6961] animate-pulse ring-1 ring-[#ff453a]/60"
              : transcribing
                ? "bg-[#0a84ff]/25 text-[#3898ff] animate-pulse"
                : "text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] hover:bg-white/10"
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
            className="h-7 px-2.5 rounded-full bg-[#ff453a]/25 text-[#ff6961] text-[11px] font-medium hover:bg-[#ff453a]/35 transition-colors shrink-0"
          >
            Stop
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void orionIpc.openSettingsWindow()}
            className="w-7 h-7 rounded-full flex items-center justify-center text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] hover:bg-white/10 transition-colors shrink-0"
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
                className="orion-glass inline-flex items-center gap-1.5 px-2 py-1 rounded-full text-[11px] text-[var(--orion-text-primary)]"
              >
                {isImage && (
                  <img
                    src={`data:${att.mime_type};base64,${att.data_base64}`}
                    alt={att.file_name ?? "preview"}
                    className="w-6 h-6 rounded-md object-cover border border-white/15"
                  />
                )}
                <span className="max-w-[150px] truncate">{att.file_name ?? att.mime_type}</span>
                <button
                  type="button"
                  onClick={() =>
                    setAttachments((prev) => prev.filter((_, i) => i !== idx))
                  }
                  className="text-[var(--orion-text-secondary)] hover:text-white leading-none px-0.5"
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
          style={{ borderRadius: "var(--radius-pill-expanded)", maxHeight: "460px" }}
        >
          {historyOpen ? (
            <div className="flex-1 overflow-y-auto p-3 flex flex-col gap-1.5">
              <div className="flex items-center justify-between px-1 pb-1 text-[11px] text-[var(--orion-text-secondary)]">
                <span>Riwayat Lokal (SQLite — tanpa menyimpan gambar)</span>
                <button
                  type="button"
                  onClick={handleNewChat}
                  className="text-[#3898ff] hover:underline"
                >
                  + Chat Baru
                </button>
              </div>
              {conversations.length === 0 ? (
                <p className="text-xs text-[var(--orion-text-secondary)] px-1 py-4 text-center m-0">
                  Belum ada riwayat percakapan.
                </p>
              ) : (
                conversations.map((c) => (
                  <div
                    key={c.id}
                    className={`flex items-center gap-2 px-3 py-2 rounded-xl border transition-colors ${
                      c.id === conversationId
                        ? "border-[#0a84ff]/50 bg-[#0a84ff]/15"
                        : "border-transparent hover:bg-white/8"
                    }`}
                    style={{
                      background:
                        c.id === conversationId ? undefined : "var(--orion-surface-subtle)",
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => void selectConversation(c.id)}
                      className="flex-1 text-left bg-transparent border-0 p-0 cursor-pointer"
                    >
                      <div className="text-[12.5px] font-medium truncate text-[var(--orion-text-primary)]">
                        {c.title}
                      </div>
                      <div className="text-[10.5px] text-[var(--orion-text-secondary)]">
                        {c.message_count} pesan
                      </div>
                    </button>
                    <button
                      type="button"
                      onClick={() => void removeConversation(c.id)}
                      className="w-6 h-6 rounded-full text-[var(--orion-text-secondary)] hover:text-[#ff453a] hover:bg-white/10 transition-colors"
                      title="Hapus percakapan"
                      aria-label="Hapus percakapan"
                    >
                      ×
                    </button>
                  </div>
                ))
              )}
            </div>
          ) : (
            <div ref={scrollRef} className="flex-1 overflow-y-auto px-4 py-3 flex flex-col gap-3">
              {messages.map((msg) => (
                <div
                  key={msg.id}
                  className={
                    msg.role === "user"
                      ? "self-end max-w-[88%] px-3 py-2 rounded-2xl rounded-tr-sm text-[12.5px]"
                      : "w-full"
                  }
                  style={
                    msg.role === "user"
                      ? { background: "var(--orion-surface-user)" }
                      : undefined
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
                              className="text-[10px] px-1.5 py-0.5 rounded bg-black/20 opacity-85"
                            >
                              📎 {name}
                            </span>
                          ))}
                        </div>
                      )}
                    </div>
                  ) : (
                    <MarkdownView content={msg.content} />
                  )}
                </div>
              ))}

              {streaming && (
                <div className="w-full">
                  {streamingText ? (
                    <MarkdownView content={streamingText} />
                  ) : (
                    <span className="text-xs text-[var(--orion-text-secondary)] animate-pulse">
                      Orion sedang berpikir…
                    </span>
                  )}
                </div>
              )}

              {error && (
                <div className="text-xs px-3 py-2 rounded-xl bg-[#ff453a]/15 border border-[#ff453a]/35 text-[#ff6961]">
                  {error}
                </div>
              )}
            </div>
          )}

          <div
            className="flex items-center justify-between px-3 py-2 border-t text-[11px]"
            style={{ borderColor: "var(--orion-glass-border)" }}
          >
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={handleNewChat}
                className="px-2.5 py-1 rounded-lg hover:bg-white/10 text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] transition-colors"
              >
                New Chat
              </button>
              <span className="px-2 py-0.5 rounded-full text-[10px] text-[var(--orion-text-secondary)] bg-white/8">
                {appState?.active_provider_id ?? "ai"}
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              {(streamingText || lastAssistant) && (
                <>
                  <button
                    type="button"
                    onClick={handleSpeakToggle}
                    className={`px-2 py-1 rounded-lg transition-colors ${
                      speaking
                        ? "bg-[#0a84ff]/30 text-[#64b5ff]"
                        : "bg-white/10 hover:bg-white/15 text-[var(--orion-text-primary)]"
                    }`}
                    title={speaking ? "Stop suara" : "Bacakan jawaban (TTS 4 bahasa)"}
                  >
                    {speaking ? "Stop 🔊" : "🔊"}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleCopyLast()}
                    className="px-2.5 py-1 rounded-lg bg-white/10 hover:bg-white/15 text-[var(--orion-text-primary)] transition-colors"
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
                className="px-2 py-1 rounded-lg hover:bg-white/10 text-[var(--orion-text-secondary)] transition-colors"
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
