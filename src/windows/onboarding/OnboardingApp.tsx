import { useEffect, useState } from "react";
import {
  orionIpc,
  type OrionPreferences,
  type ProviderConfig,
  type VoiceMode,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";

const LANGS = [
  { code: "id", label: "Indonesia" },
  { code: "en", label: "English" },
  { code: "zh", label: "Mandarin (中文)" },
  { code: "tl", label: "Tagalog" },
];

export function OnboardingApp() {
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [prefs, setPrefs] = useState<OrionPreferences | null>(null);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [selectedId, setSelectedId] = useState("gemini");
  const [apiKey, setApiKey] = useState("");
  const [testResult, setTestResult] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    void Promise.all([orionIpc.getPreferences(), orionIpc.listProviderConfigs()]).then(
      ([p, list]) => {
        setPrefs(p);
        applyTheme(p.theme);
        setProviders(list);
        setSelectedId(p.active_provider_id || "gemini");
      },
    );
  }, []);

  const current = providers.find((p) => p.id === selectedId);

  async function saveKeyAndTest() {
    if (!current) return;
    setTestResult(null);
    try {
      await orionIpc.setActiveProvider(current.id);
      if (current.requires_api_key && apiKey.trim()) {
        await orionIpc.saveApiKey(current.id, apiKey.trim());
        setApiKey("");
      }
      const msg = await orionIpc.testProviderConnection(current.id);
      setTestResult({ ok: true, text: msg });
      setProviders(await orionIpc.listProviderConfigs());
    } catch (err) {
      setTestResult({ ok: false, text: String(err) });
    }
  }

  async function updatePrefs(patch: Partial<OrionPreferences>) {
    if (!prefs) return;
    const saved = await orionIpc.updatePreferences({ ...prefs, ...patch });
    setPrefs(saved);
  }

  function toggleLang(code: string) {
    if (!prefs) return;
    const has = prefs.voice_languages.includes(code);
    const next = has
      ? prefs.voice_languages.filter((l) => l !== code)
      : [...prefs.voice_languages, code];
    if (next.length === 0) return;
    void updatePrefs({ voice_languages: next });
  }

  return (
    <div
      className="orion-glass h-screen w-screen flex flex-col overflow-hidden select-none"
      style={{ borderRadius: "18px" }}
    >
      <div
        data-tauri-drag-region
        className="h-11 px-4 flex items-center justify-between border-b border-white/10 shrink-0"
      >
        <div data-tauri-drag-region className="flex items-center gap-2 text-xs font-medium">
          <span className="w-2.5 h-2.5 rounded-full bg-gradient-to-br from-[#64b5ff] to-[#b388ff]" />
          Setup Orion · Langkah {step} / 3
        </div>
        <button
          type="button"
          onClick={() => void orionIpc.closeOnboardingWindow()}
          className="text-white/60 hover:text-white text-sm px-1"
          aria-label="Lewati"
        >
          ×
        </button>
      </div>

      <main className="flex-1 p-6 flex flex-col gap-4 overflow-y-auto">
        {step === 1 && (
          <>
            <div>
              <h1 className="text-lg font-semibold m-0">Pilih AI Provider (BYOK)</h1>
              <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                API Key disimpan aman di Windows Credential Manager, bukan file teks.
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              {providers.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => {
                    setSelectedId(p.id);
                    setTestResult(null);
                  }}
                  className={`px-3 py-1.5 rounded-lg border text-xs ${
                    selectedId === p.id
                      ? "border-[#0a84ff] bg-[#0a84ff]/20 text-white"
                      : "border-white/15 bg-white/5 text-[var(--orion-text-secondary)]"
                  }`}
                >
                  {p.label}
                </button>
              ))}
            </div>
            {current?.requires_api_key && (
              <input
                type="password"
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder={
                  current.masked_api_key
                    ? `Tersimpan: ${current.masked_api_key} (isi untuk ganti)`
                    : `Masukkan API Key ${current.label}…`
                }
                className="px-3 py-2 rounded-xl bg-black/30 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
              />
            )}
            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={() => void saveKeyAndTest()}
                className="px-3.5 py-1.5 rounded-lg bg-white/12 border border-white/15 text-xs hover:bg-white/20"
              >
                Simpan &amp; Test Connection
              </button>
              {testResult && (
                <span
                  className={`text-xs ${
                    testResult.ok ? "text-[#30d158]" : "text-[#ff6961]"
                  }`}
                >
                  {testResult.ok ? `✓ ${testResult.text}` : `✗ ${testResult.text}`}
                </span>
              )}
            </div>
          </>
        )}

        {step === 2 && prefs && (
          <>
            <div>
              <h1 className="text-lg font-semibold m-0">Bahasa &amp; Mode Suara</h1>
              <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                Orion mendukung code-switching alami di 4 bahasa utama.
              </p>
            </div>
            <div className="grid grid-cols-2 gap-2.5">
              {LANGS.map((l) => {
                const active = prefs.voice_languages.includes(l.code);
                return (
                  <button
                    key={l.code}
                    type="button"
                    onClick={() => toggleLang(l.code)}
                    className={`px-3 py-2.5 rounded-xl border text-xs text-left ${
                      active
                        ? "border-[#0a84ff] bg-[#0a84ff]/20 text-white"
                        : "border-white/15 bg-white/5 text-[var(--orion-text-secondary)]"
                    }`}
                  >
                    {active ? "✓ " : ""}
                    {l.label}
                  </button>
                );
              })}
            </div>
            <div className="flex gap-2 pt-1">
              {(
                [
                  { id: "push_to_talk", label: "Push-to-Talk (Aman & Hemat)" },
                  { id: "wake_word", label: 'Always-On ("Hey Orion")' },
                ] as { id: VoiceMode; label: string }[]
              ).map((m) => (
                <button
                  key={m.id}
                  type="button"
                  onClick={() => void updatePrefs({ voice_mode: m.id })}
                  className={`px-3 py-1.5 rounded-lg border text-xs ${
                    prefs.voice_mode === m.id
                      ? "border-[#0a84ff] bg-[#0a84ff]/20 text-white"
                      : "border-white/15 bg-white/5 text-[var(--orion-text-secondary)]"
                  }`}
                >
                  {m.label}
                </button>
              ))}
            </div>
          </>
        )}

        {step === 3 && prefs && (
          <>
            <div>
              <h1 className="text-lg font-semibold m-0">Privasi &amp; Kursor Orion</h1>
              <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                Semua siap! Konfirmasi perlindungan privasi dan kursor multiplayer Orion.
              </p>
            </div>
            <div className="rounded-xl border border-white/10 bg-white/5 p-4 flex flex-col gap-3 text-xs">
              <label className="flex items-center justify-between gap-3 cursor-pointer">
                <span>
                  <strong>Auto-Privacy Protect</strong> — jeda otomatis saat Password Manager,
                  Incognito, Banking, atau WhatsApp terbuka + redaksi PII lokal.
                </span>
                <input
                  type="checkbox"
                  checked={prefs.auto_privacy_protect}
                  onChange={(e) =>
                    void updatePrefs({ auto_privacy_protect: e.target.checked })
                  }
                />
              </label>
              <label className="flex items-center justify-between gap-3 cursor-pointer">
                <span>
                  <strong>AI Companion Cursor ("2 Kursor di Layar")</strong> — kursor click-through
                  bernama Orion yang tidak menghalangi klikmu.
                </span>
                <input
                  type="checkbox"
                  checked={prefs.ai_cursor_enabled}
                  onChange={(e) =>
                    void updatePrefs({ ai_cursor_enabled: e.target.checked })
                  }
                />
              </label>
              <div className="text-[11px] text-[var(--orion-text-secondary)] border-t border-white/10 pt-2">
                Shortcut Floating Pill: <strong className="text-white">{prefs.shortcut}</strong>{" "}
                (bisa diubah kapan saja di Settings atau lewat klik Status Dot).
              </div>
            </div>
          </>
        )}
      </main>

      <footer className="h-14 px-6 border-t border-white/10 flex items-center justify-between shrink-0">
        <button
          type="button"
          onClick={() => (step === 1 ? void orionIpc.completeOnboarding() : setStep((s) => (s - 1) as 1 | 2 | 3))}
          className="px-3 py-1.5 rounded-lg text-xs text-[var(--orion-text-secondary)] hover:text-white"
        >
          {step === 1 ? "Lewati Dulu" : "Kembali"}
        </button>
        {step < 3 ? (
          <button
            type="button"
            onClick={() => setStep((s) => (s + 1) as 1 | 2 | 3)}
            className="px-4 py-1.5 rounded-lg bg-[#0a84ff] text-white text-xs font-medium"
          >
            Lanjut
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void orionIpc.completeOnboarding()}
            className="px-4 py-1.5 rounded-lg bg-[#30d158] text-black text-xs font-semibold"
          >
            Mulai Pakai Orion
          </button>
        )}
      </footer>
    </div>
  );
}
