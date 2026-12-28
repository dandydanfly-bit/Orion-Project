import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { onAiChunk, orionIpc, type AppStateSnapshot } from "../../lib/ipc";

export function PillApp() {
  const [input, setInput] = useState("");
  const [answer, setAnswer] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [appState, setAppState] = useState<AppStateSnapshot | null>(null);

  useEffect(() => {
    void orionIpc.getAppState().then(setAppState).catch(() => {});

    let unlisten: (() => void) | undefined;
    void onAiChunk((chunk) => {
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
      unlisten = fn;
    });

    const onKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") {
        void orionIpc.hidePillWindow();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      unlisten?.();
    };
  }, []);

  async function submitPrompt(e?: FormEvent) {
    e?.preventDefault();
    const trimmed = input.trim();
    if (!trimmed || streaming) return;

    setError(null);
    setAnswer("");
    setStreaming(true);

    try {
      await orionIpc.sendChatMessage({ user_message: trimmed });
      setInput("");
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

  return (
    <div className="flex flex-col gap-2 p-2 h-screen w-screen box-border">
      <form
        onSubmit={submitPrompt}
        className="orion-glass flex items-center gap-3 px-4 h-[54px] shrink-0"
        style={{ borderRadius: "var(--radius-pill)" }}
      >
        <div
          className={`w-3 h-3 rounded-full shrink-0 transition-transform ${
            streaming ? "bg-[#0a84ff] animate-pulse scale-110" : "bg-[#0a84ff]/80"
          }`}
          title={appState?.active_provider_id ?? "Orion"}
        />
        <textarea
          rows={1}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="Tanya Orion, atau geser file ke sini..."
          className="flex-1 bg-transparent outline-none resize-none text-sm leading-6 text-[var(--orion-text-primary)] placeholder:text-[var(--orion-text-secondary)]"
          autoFocus
        />
        <button
          type="button"
          onClick={() => void orionIpc.openSettingsWindow()}
          className="text-xs px-2.5 py-1 rounded-full border border-white/15 text-[var(--orion-text-secondary)] hover:text-white transition-colors"
          title="Settings"
        >
          ⚙
        </button>
      </form>

      {(answer || error || streaming) && (
        <section
          className="orion-glass flex-1 overflow-y-auto px-4 py-3 text-sm leading-relaxed select-text"
          style={{ borderRadius: "var(--radius-pill-expanded)", maxHeight: "460px" }}
        >
          {error ? (
            <p className="text-[#ff453a] m-0">{error}</p>
          ) : (
            <pre className="m-0 whitespace-pre-wrap font-[var(--orion-font-sans)]">
              {answer || "Thinking..."}
            </pre>
          )}
        </section>
      )}
    </div>
  );
}
