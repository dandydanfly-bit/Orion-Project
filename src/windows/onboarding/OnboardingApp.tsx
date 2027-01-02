import { useEffect, useState } from "react";
import {
  onPreferencesUpdated,
  orionIpc,
  type LocalAiDiscoveryReport,
  type OrionPreferences,
  type ProviderConfig,
  type ProviderKind,
  type VoiceMode,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";

const LANGS = [
  { code: "id", label: "Indonesia", sub: "Bahasa Utama" },
  { code: "en", label: "English", sub: "Global" },
  { code: "zh", label: "Mandarin (中文)", sub: "Code-switching" },
  { code: "tl", label: "Tagalog", sub: "Code-switching" },
];

const STEPS: { id: 1 | 2 | 3; label: string }[] = [
  { id: 1, label: "Provider" },
  { id: 2, label: "Suara" },
  { id: 3, label: "Privasi" },
];

function MiniSwitch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className="w-10 h-6 rounded-full p-0.5 transition-[background-color] shrink-0 cursor-pointer border-0"
      style={{
        background: checked ? "var(--ui-success)" : "var(--ui-switch-off)",
      }}
    >
      <span
        className={`block w-5 h-5 rounded-full transition-transform ${
          checked ? "translate-x-4" : "translate-x-0"
        }`}
        style={{
          background: "#f4f5f7",
        }}
      />
    </button>
  );
}

export function OnboardingApp() {
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [prefs, setPrefs] = useState<OrionPreferences | null>(null);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [selectedId, setSelectedId] = useState("gemini");
  const [customMode, setCustomMode] = useState(false);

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
    let mounted = true;
    void Promise.allSettled([orionIpc.getPreferences(), orionIpc.listProviderConfigs()]).then(
      ([pRes, listRes]) => {
        if (!mounted) return;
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

    void orionIpc
      .discoverLocalAi()
      .then((report) => {
        if (mounted) setDiscovery(report);
      })
      .catch(() => {});

    const unlistenPromise = onPreferencesUpdated((next) => {
      if (!mounted) return;
      setPrefs(next);
      applyTheme(next.theme);
    });

    return () => {
      mounted = false;
      void unlistenPromise.then((fn) => fn());
    };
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
    applyTheme(saved.theme);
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

  const installedLocalAis = discovery?.local_ais.filter((a) => a.installed_on_disk || a.running) ?? [];

  return (
    <div className="orion-shell h-screen w-screen flex flex-col overflow-hidden select-none">
      {/* Draggable Titlebar with 3-Step Pill Progress */}
      <header
        data-tauri-drag-region
        className="orion-titlebar h-12 px-4 flex items-center justify-between gap-3 shrink-0"
      >
        <div data-tauri-drag-region className="flex items-center gap-2 text-xs font-semibold tracking-tight shrink-0">
          <span className="orion-orb w-2.5 h-2.5 rounded-full" />
          <span>Setup Orion</span>
        </div>

        <nav className="flex items-center gap-1.5" aria-label="Langkah setup">
          {STEPS.map((item, idx) => {
            const isCurrent = step === item.id;
            const isDone = step > item.id;
            return (
              <div key={item.id} className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setStep(item.id)}
                  className="flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[11px] font-medium transition-[background-color,border-color,color] cursor-pointer"
                  style={{
                    background: isCurrent
                      ? "var(--ui-accent-soft)"
                      : isDone
                        ? "var(--ui-success-soft)"
                        : "transparent",
                    border: `1px solid ${
                      isCurrent
                        ? "var(--ui-accent-border)"
                        : isDone
                          ? "var(--ui-success-border)"
                          : "var(--ui-border)"
                    }`,
                    color: isCurrent
                      ? "var(--ui-accent-text)"
                      : isDone
                        ? "var(--ui-success-text)"
                        : "var(--orion-text-secondary)",
                  }}
                >
                  <span
                    className="w-4 h-4 rounded-full inline-flex items-center justify-center text-[10px] font-semibold"
                    style={{
                      background: isCurrent
                        ? "var(--ui-accent-grad)"
                        : isDone
                          ? "var(--ui-success)"
                          : "var(--ui-switch-off)",
                      color: isCurrent ? "var(--ui-bg-solid)" : isDone ? "#ffffff" : "var(--orion-text-secondary)",
                    }}
                  >
                    {isDone ? "✓" : item.id}
                  </span>
                  <span>{item.label}</span>
                </button>
                {idx < STEPS.length - 1 && (
                  <span
                    className="w-3 h-px"
                    style={{
                      background: step > item.id ? "var(--ui-success-border)" : "var(--ui-border-strong)",
                    }}
                  />
                )}
              </div>
            );
          })}
        </nav>

        <button
          type="button"
          onClick={() => void orionIpc.closeOnboardingWindow()}
          className="orion-icon-btn text-base leading-none"
          aria-label="Lewati"
          title="Tutup setup"
        >
          ×
        </button>
      </header>

      <main className="orion-scroll flex-1 p-5 flex flex-col gap-3.5 overflow-y-auto">
        {step === 1 && (
          <>
            <div>
              <h1 className="text-[17px] font-semibold m-0 tracking-tight">
                Pilih AI Provider (BYOK)
              </h1>
              <p className="orion-muted text-xs mt-1 mb-0">
                Pilih dari 12+ provider cloud BYOK atau hubungkan server AI lokal (Ollama / LM Studio) di perangkatmu.
              </p>
            </div>

            {discovery && (
              <div className="orion-card-accent px-3.5 py-2.5 text-[11px] flex items-center justify-between gap-3">
                <div className="min-w-0 leading-relaxed">
                  <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5">
                    <strong>{discovery.system.os_name}</strong>
                    <span className="orion-tertiary">·</span>
                    <span>RAM {discovery.system.total_ram_gb} GB</span>
                    <span className="orion-tertiary">·</span>
                    <span>
                      Saran lokal:{" "}
                      <span className="font-semibold" style={{ color: "var(--ui-success-text)" }}>
                        {discovery.system.recommended_model}
                      </span>
                    </span>
                  </div>
                  {installedLocalAis.length > 0 && (
                    <div className="truncate mt-0.5" style={{ color: "var(--ui-accent-text)" }}>
                      Lokal terdeteksi:{" "}
                      {installedLocalAis
                        .map((a) => `${a.label}${a.running ? " (Aktif)" : ""}`)
                        .join(", ")}
                    </div>
                  )}
                </div>
                {installedLocalAis.length > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      const local = installedLocalAis[0];
                      const pickedModel =
                        local.models[0]?.name || discovery.system.recommended_model;
                      void orionIpc
                        .activateDiscoveredLocalAi({
                          providerId: local.id,
                          label: local.label,
                          baseUrl: local.base_url,
                          model: pickedModel,
                        })
                        .then(async () => {
                          const list = await orionIpc.listProviderConfigs();
                          setProviders(list);
                          setCustomMode(false);
                          setSelectedId(local.id);
                          syncFields(list.find((x) => x.id === local.id));
                          setTestResult({
                            ok: true,
                            text: `${local.label} (${pickedModel}) aktif!`,
                          });
                        })
                        .catch((err) => setTestResult({ ok: false, text: String(err) }));
                    }}
                    className="orion-btn text-[11px] px-2.5 py-1.5 shrink-0"
                  >
                    Pakai Lokal
                  </button>
                )}
              </div>
            )}

            <div className="flex flex-wrap gap-1.5">
              {providers.map((p) => {
                const selected = !customMode && selectedId === p.id;
                return (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => {
                      setCustomMode(false);
                      setSelectedId(p.id);
                      syncFields(p);
                    }}
                    className={`orion-chip ${selected ? "orion-chip-active" : ""}`}
                  >
                    {p.has_api_key && (
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ background: "var(--ui-success)" }}
                        title="API Key tersimpan"
                      />
                    )}
                    <span>{p.label}</span>
                  </button>
                );
              })}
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
                className={`orion-chip ${
                  customMode ? "orion-chip-custom-active" : "orion-chip-dashed"
                }`}
              >
                + Custom Provider
              </button>
            </div>

            <div className="orion-card p-3.5 flex flex-col gap-2.5">
              {customMode && (
                <div className="grid grid-cols-2 gap-2.5">
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="orion-muted">Nama Provider</span>
                    <input
                      value={customName}
                      onChange={(e) => setCustomName(e.target.value)}
                      placeholder="contoh: Cerebras / Qwen / Proxy"
                      className="orion-input"
                    />
                  </label>
                  <label className="flex flex-col gap-1 text-[11px]">
                    <span className="orion-muted">Tipe API</span>
                    <select
                      value={customKind}
                      onChange={(e) => setCustomKind(e.target.value as ProviderKind)}
                      className="orion-input"
                    >
                      <option value="openai_compat">OpenAI-Compatible</option>
                      <option value="gemini">Google Gemini</option>
                      <option value="anthropic">Anthropic Claude</option>
                      <option value="ollama">Local / Tanpa API Key</option>
                    </select>
                  </label>
                </div>
              )}

              <div className="grid grid-cols-2 gap-2.5">
                <label className="flex flex-col gap-1 text-[11px]">
                  <span className="orion-muted">Model Utama</span>
                  <input
                    value={model}
                    onChange={(e) => setModel(e.target.value)}
                    placeholder="contoh: gemini-3.8-flash"
                    className="orion-input"
                  />
                </label>
                <label className="flex flex-col gap-1 text-[11px]">
                  <span className="orion-muted">Fast Model (Opsional)</span>
                  <input
                    value={fastModel}
                    onChange={(e) => setFastModel(e.target.value)}
                    placeholder="Otomatis ikut model utama"
                    className="orion-input"
                  />
                </label>
              </div>

              <label className="flex flex-col gap-1 text-[11px]">
                <span className="orion-muted">Base URL Endpoint</span>
                <input
                  value={baseUrl}
                  onChange={(e) => setBaseUrl(e.target.value)}
                  placeholder="https://api.example.com/v1"
                  className="orion-input"
                />
              </label>

              {needsKey && (
                <label className="flex flex-col gap-1 text-[11px]">
                  <span className="orion-muted">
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
                    className="orion-input"
                  />
                </label>
              )}

              <div className="flex items-center gap-3 pt-1">
                <button
                  type="button"
                  onClick={() => void saveAndTest()}
                  className="orion-btn orion-btn-primary shrink-0"
                >
                  Simpan &amp; Test Connection
                </button>
                {testResult && (
                  <span
                    className="text-xs truncate"
                    style={{
                      color: testResult.ok ? "var(--ui-success-text)" : "var(--ui-danger-text)",
                    }}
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
              <h1 className="text-[17px] font-semibold m-0 tracking-tight">
                Bahasa &amp; Mode Suara
              </h1>
              <p className="orion-muted text-xs mt-1 mb-0">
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
                    className="px-3.5 py-3 rounded-xl text-left transition-[background-color,border-color,color] cursor-pointer flex items-center justify-between gap-2"
                    style={{
                      background: active ? "var(--ui-accent-soft)" : "var(--ui-card)",
                      border: `1px solid ${active ? "var(--ui-accent-border)" : "var(--ui-border)"}`,
                      color: active ? "var(--ui-accent-text)" : "var(--orion-text-primary)",
                      boxShadow: "var(--ui-specular)",
                    }}
                  >
                    <div>
                      <div className="text-xs font-semibold">{l.label}</div>
                      <div className="orion-muted text-[10.5px] mt-0.5">{l.sub}</div>
                    </div>
                    <span
                      className="w-5 h-5 rounded-full inline-flex items-center justify-center text-[11px] font-bold shrink-0"
                      style={{
                        background: active ? "var(--ui-accent-grad)" : "var(--ui-switch-off)",
                        color: active ? "var(--ui-bg-solid)" : "var(--orion-text-secondary)",
                      }}
                    >
                      {active ? "✓" : "+"}
                    </span>
                  </button>
                );
              })}
            </div>

            <div className="orion-card p-3.5 flex flex-col gap-2.5">
              <div className="text-xs font-semibold">Mode Aktivasi Mikrofon</div>
              <div className="grid grid-cols-3 gap-2">
                {(
                  [
                    {
                      id: "push_to_talk",
                      label: "Push-to-Talk",
                      sub: "Paling aman & hemat",
                    },
                    {
                      id: "wake_word",
                      label: '"Hey Orion"',
                      sub: "Panggil nama Orion",
                    },
                    {
                      id: "full_mic",
                      label: "Full Mic On",
                      sub: "100% aktif tanpa ulang nama",
                    },
                  ] as { id: VoiceMode; label: string; sub: string }[]
                ).map((m) => {
                  const active = prefs.voice_mode === m.id;
                  return (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() =>
                        void updatePrefs({
                          voice_mode: m.id,
                          voice_listening_enabled:
                            m.id === "wake_word" || m.id === "full_mic"
                              ? true
                              : prefs.voice_listening_enabled,
                        })
                      }
                      className={`orion-chip flex-col items-start gap-0.5 py-2 px-3 ${
                        active ? "orion-chip-active" : ""
                      }`}
                    >
                      <span className="font-semibold text-[11.5px]">{m.label}</span>
                      <span className="orion-muted text-[10px] font-normal">{m.sub}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          </>
        )}

        {step === 3 && prefs && (
          <>
            <div>
              <h1 className="text-[17px] font-semibold m-0 tracking-tight">
                Privasi &amp; Kursor Orion
              </h1>
              <p className="orion-muted text-xs mt-1 mb-0">
                Semua siap! Konfirmasi perlindungan privasi dan kursor multiplayer Orion.
              </p>
            </div>
            <div className="orion-card p-4 flex flex-col gap-3.5 text-xs">
              <div className="flex items-center justify-between gap-4">
                <div>
                  <div className="font-semibold text-[12.5px]">Auto-Privacy Protect</div>
                  <div className="orion-muted text-[11px] mt-0.5 leading-relaxed">
                    Jeda otomatis saat Password Manager, Incognito, Banking, atau WhatsApp terbuka + redaksi PII lokal.
                  </div>
                </div>
                <MiniSwitch
                  checked={prefs.auto_privacy_protect}
                  onChange={(v) => void updatePrefs({ auto_privacy_protect: v })}
                  label="Auto-Privacy Protect"
                />
              </div>

              <div className="border-t orion-divider pt-3.5 flex items-center justify-between gap-4">
                <div>
                  <div className="font-semibold text-[12.5px]">
                    AI Companion Cursor (&ldquo;2 Kursor di Layar&rdquo;)
                  </div>
                  <div className="orion-muted text-[11px] mt-0.5 leading-relaxed">
                    Kursor click-through bernama Orion yang mendampingimu tanpa menghalangi klik mouse asli.
                  </div>
                </div>
                <MiniSwitch
                  checked={prefs.ai_cursor_enabled}
                  onChange={(v) => void updatePrefs({ ai_cursor_enabled: v })}
                  label="AI Companion Cursor"
                />
              </div>

              <div
                className="border-t orion-divider pt-3 text-[11px] orion-muted flex flex-wrap items-center gap-1.5"
              >
                <span>Panggil Pill kapan saja dengan</span>
                <kbd
                  className="px-1.5 py-0.5 rounded font-mono text-[10.5px] font-semibold"
                  style={{
                    background: "var(--ui-card-hover)",
                    border: "1px solid var(--ui-border-strong)",
                    color: "var(--orion-text-primary)",
                  }}
                >
                  Double-tap Ctrl
                </kbd>
                <span>atau</span>
                <kbd
                  className="px-1.5 py-0.5 rounded font-mono text-[10.5px] font-semibold"
                  style={{
                    background: "var(--ui-card-hover)",
                    border: "1px solid var(--ui-border-strong)",
                    color: "var(--orion-text-primary)",
                  }}
                >
                  {prefs.shortcut}
                </kbd>
              </div>
            </div>
          </>
        )}
      </main>

      <footer
        className="h-14 px-5 border-t orion-divider flex items-center justify-between shrink-0"
        style={{ background: "var(--ui-sidebar)" }}
      >
        <button
          type="button"
          onClick={() =>
            step === 1
              ? void orionIpc.completeOnboarding()
              : setStep((s) => (s - 1) as 1 | 2 | 3)
          }
          className="orion-btn orion-btn-ghost"
        >
          {step === 1 ? "Lewati Dulu" : "Kembali"}
        </button>
        {step < 3 ? (
          <button
            type="button"
            onClick={() => setStep((s) => (s + 1) as 1 | 2 | 3)}
            className="orion-btn orion-btn-primary px-4"
          >
            Lanjut
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void orionIpc.completeOnboarding()}
            className="orion-btn orion-btn-success-solid px-4 font-semibold"
          >
            Mulai Pakai Orion
          </button>
        )}
      </footer>
    </div>
  );
}
