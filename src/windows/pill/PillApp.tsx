import {
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import {
  onAiChunk,
  onStatusChanged,
  orionIpc,
  type AppStateSnapshot,
  type Attachment,
} from "../../lib/ipc";

const MAX_ATTACHMENT_BYTES = 8 * 1024 * 1024; // 8 MB safety cap per dropped file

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
        file_name: file.name,
      });
    };
    reader.readAsDataURL(file);
  });
}

export function PillApp() {
  const [input, setInput] = useState("");
  const [answer, setAnswer] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [attachScreen, setAttachScreen] = useState(true);
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [appState, setAppState] = useState<AppStateSnapshot | null>(null);
  const [lastPrompt, setLastPrompt] = useState<string | null>(null);

  const activeReqRef = useRef<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const answerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    void orionIpc.getAppState().then(setAppState).catch(() => {});

    let unlistenChunk: (() => void) | undefined;
    let unlistenStatus: (() => void) | undefined;

    void onAiChunk((chunk) => {
      if (activeReqRef.current && chunk.request_id !== activeReqRef.current) {
        return;
      }
      if (chunk.error) {
        setError(chunk.error);
        setStreaming(false);
        return;
      }
      if (chunk.delta) {
        setAnswer((prev) => prev + chunk.delta);
      }
      if (chunk.done) {
        setStreaming(false);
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

    const onKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") {
        void orionIpc.hidePillWindow();
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      unlistenChunk?.();
      unlistenStatus?.();
    };
  }, []);

  useEffect(() => {
    if (streaming && answerRef.current) {
      answerRef.current.scrollTop = answerRef.current.scrollHeight;
    }
  }, [answer, streaming]);

  // Dynamically resize the Pill window so transparent empty space never blocks clicks.
  useEffect(() => {
    const hasPanel = Boolean(answer || error || streaming);
    const hasChips = attachments.length > 0;
    const targetHeight = hasPanel ? 540 : hasChips ? 120 : 76;
    void orionIpc.setPillHeight(targetHeight);
  }, [answer, error, streaming, attachments.length]);

  async function ingestFiles(fileList: FileList | null) {
    if (!fileList || fileList.length === 0) return;
    setError(null);
    const added: Attachment[] = [];
    for (const file of Array.from(fileList)) {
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
    setError(null);
    setAnswer("");
    setCopied(false);
    setLastPrompt(promptText);
    setStreaming(true);

    try {
      const reqId = await orionIpc.sendChatMessage({
        user_message: promptText,
        attach_screen_context: attachScreen,
        dropped_files: attachments,
      });
      activeReqRef.current = reqId;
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
    setStreaming(false);
    await orionIpc.cancelActiveChat();
  }

  async function handleCopy() {
    if (!answer) return;
    try {
      await navigator.clipboard.writeText(answer);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      // Clipboard API may be blocked in rare environments.
    }
  }

  function handleNewChat() {
    activeReqRef.current = null;
    setAnswer("");
    setError(null);
    setLastPrompt(null);
    setAttachments([]);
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

  return (
    <div
      className="flex flex-col gap-2 p-2 h-screen w-screen box-border"
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      <form
        onSubmit={submitPrompt}
        className={`orion-glass flex items-center gap-2.5 px-3.5 h-[54px] shrink-0 transition-all ${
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
              ? "border-[#0a84ff]/50 bg-[#0a84ff]/20 text-[#64b5ff]"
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
          placeholder={
            dragging
              ? "Lepaskan file di sini…"
              : "Tanya Orion, atau geser file ke sini…"
          }
          className="flex-1 bg-transparent outline-none resize-none text-[13.5px] leading-6 text-[var(--orion-text-primary)] placeholder:text-[var(--orion-text-secondary)]"
          autoFocus
        />

        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept="image/*,.pdf,.txt,.md,.rs,.ts,.tsx,.js,.json,.py"
          className="hidden"
          onChange={(e) => {
            void ingestFiles(e.target.files);
            e.target.value = "";
          }}
        />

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
          onClick={() => void orionIpc.toggleVoiceListening()}
          className={`w-7 h-7 rounded-full flex items-center justify-center transition-colors shrink-0 ${
            appState?.voice_listening_enabled
              ? "bg-[#0a84ff]/25 text-[#64b5ff]"
              : "text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] hover:bg-white/10"
          }`}
          title="Voice Push-to-Talk (STT 4 bahasa di Tahap 5)"
          aria-label="Toggle voice"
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
          {attachments.map((att, idx) => (
            <span
              key={`${att.file_name}-${idx}`}
              className="orion-glass inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[11px] text-[var(--orion-text-primary)]"
            >
              <span className="max-w-[160px] truncate">{att.file_name ?? att.mime_type}</span>
              <button
                type="button"
                onClick={() =>
                  setAttachments((prev) => prev.filter((_, i) => i !== idx))
                }
                className="text-[var(--orion-text-secondary)] hover:text-white leading-none"
                aria-label="Hapus lampiran"
              >
                ×
              </button>
            </span>
          ))}
        </div>
      )}

      {(answer || error || streaming) && (
        <section
          className="orion-glass flex flex-col overflow-hidden"
          style={{ borderRadius: "var(--radius-pill-expanded)", maxHeight: "460px" }}
        >
          {lastPrompt && (
            <div className="flex items-center justify-between gap-2 px-4 py-2 border-b border-white/10 text-[11px] text-[var(--orion-text-secondary)]">
              <span className="truncate">{lastPrompt}</span>
              <span className="px-2 py-0.5 rounded-full bg-white/10 text-[10px] shrink-0">
                {appState?.active_provider_id ?? "ai"}
              </span>
            </div>
          )}

          <div
            ref={answerRef}
            className="flex-1 overflow-y-auto px-4 py-3 text-[13px] leading-relaxed select-text"
          >
            {error ? (
              <p className="text-[#ff453a] m-0">{error}</p>
            ) : (
              <pre className="m-0 whitespace-pre-wrap font-[var(--orion-font-sans)]">
                {answer || "Orion sedang berpikir…"}
              </pre>
            )}
          </div>

          <div className="flex items-center justify-between px-3 py-2 border-t border-white/10 text-[11px]">
            <button
              type="button"
              onClick={handleNewChat}
              className="px-2.5 py-1 rounded-lg hover:bg-white/10 text-[var(--orion-text-secondary)] hover:text-[var(--orion-text-primary)] transition-colors"
            >
              New Chat
            </button>
            <div className="flex items-center gap-1.5">
              {answer && (
                <button
                  type="button"
                  onClick={() => void handleCopy()}
                  className="px-2.5 py-1 rounded-lg bg-white/10 hover:bg-white/15 text-[var(--orion-text-primary)] transition-colors"
                >
                  {copied ? "Copied ✓" : "Copy"}
                </button>
              )}
              <button
                type="button"
                onClick={() => void orionIpc.hidePillWindow()}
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
