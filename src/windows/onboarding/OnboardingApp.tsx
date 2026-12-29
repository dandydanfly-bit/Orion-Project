import { useEffect, useState } from "react";
import {
  orionIpc,
  type LocalAiDiscoveryReport,
  type OrionPreferences,
  type ProviderConfig,
  type ProviderKind,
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
  const [customMode, setCustomMode] = useState(false);

  // Editable provider fields (works for both built-in and custom providers)
  const [customName, setCustomName] = useState("");
  const [customKind, setCustomKind] = useState<ProviderKind>("openai_compat");
  const [baseUrl, setBaseUrl] = useState("");
  const [model, setModel] = useState("");
  const [fastModel, setFastModel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [discovery, setDiscovery] = useState<LocalAiDiscoveryReport | null>(null);
  const [testResult, setTestResult] = useState<{ ok: boolean; text: string } | null>(null);

  function syncFields(p: ProviderConfig | undefined) {
    if (!p) return;
    setBaseUrl(p.base_url);
    setModel(p.model);
    setFastModel(p.fast_model ?? "");
    setApiKey("");
    setTestResult(null);
  }

  useEffect(() => {
    void Promise.allSettled([orionIpc.getPreferences(), orionIpc.listProviderConfigs()]).then(
      ([pRes, listRes]) => {
        const p = pRes.status === "fulfilled" ? pRes.value : null;
        const list = listRes.status === "fulfilled" ? listRes.value : [];
        if (p) {
          setPrefs(p);
          applyTheme(p.theme);
        }
        setProviders(list);
        const initialId = p?.active_provider_id || list[0]?.id || "gemini";
        setSelectedId(initialId);
        syncFields(list.find((item) => item.id === initialId) ?? list[0]);
      },
    );
    void orionIpc.discoverLocalAi().then(setDiscovery).catch(() => {});
  }, []);

  const current = providers.find((p) => p.id === selectedId);
  const needsKey = customMode
    ? customKind !== "ollama" && customKind !== "demo"
    : Boolean(current?.requires_api_key);

  async function saveAndTest() {
    setTestResult(null);
    try {
      let targetId = selectedId;

      if (customMode) {
        const cleanName = customName.trim();
        if (!cleanName) {
          setTestResult({ ok: false, text: "Masukkan nama provider kustom terlebih dahulu." });
          return;
        }
        if (!baseUrl.trim() || !model.trim()) {
          setTestResult({ ok: false, text: "Base URL dan Nama Model wajib diisi." });
          return;
        }
        const slug = cleanName
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "-")
          .replace(/^-|-$/g, "");
        targetId = `custom-${slug || Date.now()}`;
        const updatedList = await orionIpc.saveProviderConfig({
          id: targetId,
          label: cleanName,
          kind: customKind,
          base_url: baseUrl.trim(),
          model: model.trim(),
          fast_model: fastModel.trim() || null,
        });
        setProviders(updatedList);
        setSelectedId(targetId);
        setCustomMode(false);
      } else if (current) {
        const updatedList = await orionIpc.saveProviderConfig({
          id: current.id,
          label: current.label,
          kind: current.kind,
          base_url: baseUrl.trim() || current.base_url,
          model: model.trim() || current.model,
          fast_model: fastModel.trim() || null,
        });
        setProviders(updatedList);
      }

      await orionIpc.setActiveProvider(targetId);
      if (needsKey && apiKey.trim()) {
        await orionIpc.saveApiKey(targetId, apiKey.trim());
        setApiKey("");
      }

      const msg = await orionIpc.testProviderConnection(targetId);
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
      className="h-screen w-screen flex flex-col overflow-hidden select-none"
      style={{
        background: "linear-gradient(160deg, #1d1e24 0%, #16171b 100%)",
        color: "#f5f5f7",
        border: "1px solid rgba(255, 255, 255, 0.1)",
        boxSizing: "border-box",
      }}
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

      <main className="flex-1 p-5 flex flex-col gap-3.5 overflow-y-auto">
        {step === 1 && (
          <>
            <div>
              <h1 className="text-[17px] font-semibold m-0">Pilih AI Provider (BYOK — Bebas)</h1>
              <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                Pilih dari 12+ provider, AI lokal otomatis di komputermu, atau coba Mode Demo Offline tanpa API Key.
              </p>
            </div>

            {discovery && (
              <div className="rounded-xl border border-[#0a84ff]/25 bg-[#0a84ff]/8 px-3 py-2 text-[11px] flex items-center justify-between gap-2">
                <div className="truncate">
                  <strong>{discovery.system.os_name}</strong> · RAM{" "}
                  {discovery.system.total_ram_gb} GB · Saran:{" "}
                  <span className="text-[#78e896]">{discovery.system.recommended_model}</span>
                  {discovery.local_ais.some((a) => a.installed_on_disk) && (
                    <span className="text-[#64b5ff]">
                      {" "}
                      · Lokal:{" "}
                      {discovery.local_ais
                        .filter((a) => a.installed_on_disk)
                        .map((a) => `${a.label}${a.running ? " (ON)" : ""}`)
                        .join(", ")}
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => {
                    const demo = providers.find((p) => p.id === "demo");
                    if (demo) {
                      setCustomMode(false);
                      setSelectedId("demo");
                      syncFields(demo);
                      void orionIpc.setActiveProvider("demo");
                      setTestResult({ ok: true, text: "Demo Sandbox aktif (offline, tanpa key)!" });
                    }
                  }}
                  className="px-2 py-1 rounded-md bg-white/12 border border-white/15 text-[10.5px] shrink-0"
                >
                  Coba Demo
                </button>
              </div>
            )}

            <div className="flex flex-wrap gap-1.5">
              {providers.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => {
                    setCustomMode(false);
                    setSelectedId(p.id);
                    syncFields(p);
                  }}
                  className={`px-2.5 py-1.5 rounded-lg border text-[11.5px] transition-colors ${
                    !customMode && selectedId === p.id
                      ? "border-[#0a84ff] bg-[#0a84ff]/22 text-white font-medium"
                      : "border-white/12 bg-white/5 text-[var(--orion-text-secondary)] hover:text-white"
                  }`}
                >
                  {p.label}
                </button>
              ))}
              <button
                type="button"
                onClick={() => {
                  setCustomMode(true);
                  setCustomName("");
                  setCustomKind("openai_compat");
                  setBaseUrl("https://");
                  setModel("");
                  setFastModel("");
                  setApiKey("");
                  setTestResult(null);
                }}
                className={`px-2.5 py-1.5 rounded-lg border text-[11.5px] transition-colors ${
                  customMode
                    ? "border-[#30d158] bg-[#30d158]/20 text-[#86efac] font-medium"
                    : "border-dashed border-white/25 bg-white/5 text-white/80 hover:border-white/45"
                }`}
              >
                + Custom Provider
              </button>
            </div>

            <div className="rounded-xl border border-white/10 bg-white/5 p-3.5 flex flex-col gap-2.5">
              {customMode && (
                <div className="grid grid-cols-2 gap-2.5">
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="text-[var(--orion-text-secondary)]">Nama Provider</span>
                    <input
                      value={customName}
                      onChange={(e) => setCustomName(e.target.value)}
                      placeholder="contoh: Cerebras / Qwen / Proxy"
                      className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                    />
                  </label>
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="text-[var(--orion-text-secondary)]">Tipe API</span>
                    <select
                      value={customKind}
                      onChange={(e) => setCustomKind(e.target.value as ProviderKind)}
                      className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                    >
                      <option value="openai_compat" className="bg-[#1c1c1e]">
                        OpenAI-Compatible
                      </option>
                      <option value="gemini" className="bg-[#1c1c1e]">
                        Google Gemini
                      </option>
                      <option value="anthropic" className="bg-[#1c1c1e]">
                        Anthropic Claude
                      </option>
                      <option value="ollama" className="bg-[#1c1c1e]">
                        Local / Tanpa API Key
                      </option>
                    </select>
                  </label>
                </div>
              )}

              <div className="grid grid-cols-2 gap-2.5">
                <label className="flex flex-col gap-1 text-[11px]">
                  <span className="text-[var(--orion-text-secondary)]">Model Utama</span>
                  <input
                    value={model}
                    onChange={(e) => setModel(e.target.value)}
                    placeholder="contoh: gemini-2.5-flash"
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  />
                </label>
                <label className="flex flex-col gap-1 text-[11px]">
                  <span className="text-[var(--orion-text-secondary)]">
                    Fast Model (Opsional)
                  </span>
                  <input
                    value={fastModel}
                    onChange={(e) => setFastModel(e.target.value)}
                    placeholder="Otomatis ikut model utama"
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  />
                </label>
              </div>

              <label className="flex flex-col gap-1 text-[11px]">
                <span className="text-[var(--orion-text-secondary)]">Base URL Endpoint</span>
                <input
                  value={baseUrl}
                  onChange={(e) => setBaseUrl(e.target.value)}
                  placeholder="https://api.example.com/v1"
                  className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                />
              </label>

              {needsKey && (
                <label className="flex flex-col gap-1 text-[11px]">
                  <span className="text-[var(--orion-text-secondary)]">
                    API Key (Disimpan di Windows Credential Manager){" "}
                    {!customMode && current?.masked_api_key
                      ? `· Tersimpan: ${current.masked_api_key}`
                      : ""}
                  </span>
                  <input
                    type="password"
                    value={apiKey}
                    onChange={(e) => setApiKey(e.target.value)}
                    placeholder="Tempel API Key kamu di sini…"
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  />
                </label>
              )}

              <div className="flex items-center gap-3 pt-1">
                <button
                  type="button"
                  onClick={() => void saveAndTest()}
                  className="px-3.5 py-1.5 rounded-lg bg-[#0a84ff] text-white text-xs font-medium hover:bg-[#1a8dff]"
                >
                  Simpan &amp; Test Connection
                </button>
                {testResult && (
                  <span
                    className={`text-xs truncate ${
                      testResult.ok ? "text-[#30d158]" : "text-[#ff6961]"
                    }`}
                    title={testResult.text}
                  >
                    {testResult.ok ? `✓ ${testResult.text}` : `✗ ${testResult.text}`}
                  </span>
                )}
              </div>
            </div>
          </>
        )}

        {step === 2 && prefs && (
          <>
            <div>
              <h1 className="text-[17px] font-semibold m-0">Bahasa &amp; Mode Suara</h1>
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
              <h1 className="text-[17px] font-semibold m-0">Privasi &amp; Kursor Orion</h1>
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
                Panggil Pill kapan saja dengan{" "}
                <strong className="text-white">Double-tap Ctrl</strong> atau{" "}
                <strong className="text-white">{prefs.shortcut}</strong>.
              </div>
            </div>
          </>
        )}
      </main>

      <footer className="h-14 px-6 border-t border-white/10 flex items-center justify-between shrink-0">
        <button
          type="button"
          onClick={() =>
            step === 1
              ? void orionIpc.completeOnboarding()
              : setStep((s) => (s - 1) as 1 | 2 | 3)
          }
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
