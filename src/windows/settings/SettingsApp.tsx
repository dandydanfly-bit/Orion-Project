import { useEffect, useState } from "react";
import { orionIpc, type ProviderConfig } from "../../lib/ipc";

export function SettingsApp() {
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [selectedId, setSelectedId] = useState<string>("gemini");
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  async function refresh() {
    const list = await orionIpc.listProviderConfigs();
    setProviders(list);
  }

  useEffect(() => {
    void refresh().catch(() => {});
  }, []);

  const current = providers.find((p) => p.id === selectedId);

  async function handleSaveKey() {
    if (!apiKeyInput.trim()) return;
    setStatusMsg("Menyimpan ke OS Keychain...");
    try {
      const masked = await orionIpc.saveApiKey(selectedId, apiKeyInput.trim());
      setApiKeyInput("");
      await refresh();
      setStatusMsg(`API Key tersimpan aman (${masked}).`);
    } catch (err) {
      setStatusMsg(`Gagal: ${String(err)}`);
    }
  }

  async function handleTest() {
    setStatusMsg("Menguji koneksi...");
    try {
      const msg = await orionIpc.testProviderConnection(selectedId);
      setStatusMsg(`✓ ${msg}`);
    } catch (err) {
      setStatusMsg(`✗ ${String(err)}`);
    }
  }

  return (
    <div className="orion-glass h-screen w-screen flex text-sm select-none">
      <aside className="w-[180px] border-r border-white/10 p-3 flex flex-col gap-1">
        <div className="text-xs uppercase tracking-wider text-[var(--orion-text-secondary)] px-2 py-1.5">
          Orion Settings
        </div>
        <div className="px-2 py-1.5 rounded-lg bg-white/10 font-medium">
          AI Providers (BYOK)
        </div>
        <div className="px-2 py-1.5 rounded-lg text-[var(--orion-text-secondary)]">
          General (Tahap 2)
        </div>
        <div className="px-2 py-1.5 rounded-lg text-[var(--orion-text-secondary)]">
          Screen &amp; Voice (Tahap 2+)
        </div>
        <div className="px-2 py-1.5 rounded-lg text-[var(--orion-text-secondary)]">
          Privacy &amp; Snooze (Tahap 2)
        </div>
      </aside>

      <main className="flex-1 p-5 overflow-y-auto flex flex-col gap-4">
        <header>
          <h1 className="text-base font-semibold m-0">AI Providers (BYOK)</h1>
          <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
            API Key disimpan aman di Windows Credential Manager — tidak pernah disimpan plaintext.
          </p>
        </header>

        <div className="flex flex-wrap gap-2">
          {providers.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => {
                setSelectedId(p.id);
                setStatusMsg(null);
              }}
              className={`px-3 py-1.5 rounded-lg border text-xs transition-colors ${
                selectedId === p.id
                  ? "border-[#0a84ff] bg-[#0a84ff]/20 text-white"
                  : "border-white/15 bg-white/5 text-[var(--orion-text-secondary)]"
              }`}
            >
              {p.label}
            </button>
          ))}
        </div>

        {current && (
          <section className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/5 p-4">
            <div className="text-xs text-[var(--orion-text-secondary)]">
              Endpoint: <code className="text-white/90">{current.base_url}</code> · Model:{" "}
              <code className="text-white/90">{current.model}</code>
            </div>

            {current.requires_api_key && (
              <div className="flex flex-col gap-1.5">
                <label className="text-xs text-[var(--orion-text-secondary)]">
                  API Key{" "}
                  {current.masked_api_key ? `(Tersimpan: ${current.masked_api_key})` : "(Belum diisi)"}
                </label>
                <div className="flex gap-2">
                  <input
                    type="password"
                    value={apiKeyInput}
                    onChange={(e) => setApiKeyInput(e.target.value)}
                    placeholder="Masukkan API Key baru..."
                    className="flex-1 px-3 py-1.5 rounded-lg bg-black/30 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  />
                  <button
                    type="button"
                    onClick={() => void handleSaveKey()}
                    className="px-3 py-1.5 rounded-lg bg-[#0a84ff] text-white text-xs font-medium"
                  >
                    Simpan
                  </button>
                </div>
              </div>
            )}

            <div className="flex gap-2 pt-1">
              <button
                type="button"
                onClick={() => void orionIpc.setActiveProvider(current.id)}
                className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs"
              >
                Jadikan Provider Aktif
              </button>
              <button
                type="button"
                onClick={() => void handleTest()}
                className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs"
              >
                Test Connection
              </button>
            </div>

            {statusMsg && <p className="text-xs text-white/80 m-0">{statusMsg}</p>}
          </section>
        )}
      </main>
    </div>
  );
}
