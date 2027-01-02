import { useEffect, useState, type ReactNode } from "react";
import {
  onPreferencesUpdated,
  orionIpc,
  type ActionAuditRow,
  type AgentMode,
  type BlurZone,
  type DailyUsageRow,
  type DotPosition,
  type LocalAiDiscoveryReport,
  type OrionPreferences,
  type PrivacyLevel,
  type ProviderConfig,
  type ScreenPreviewResult,
  type ThemeMode,
  type UserMemoryRow,
  type VoiceMode,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";

type TabId = "general" | "providers" | "screen_voice" | "privacy";

const CURSOR_COLORS = [
  { name: "Orion Blue", value: "#0A84FF" },
  { name: "Nebula Purple", value: "#9F7AEA" },
  { name: "Amber Glow", value: "#FFD60A" },
  { name: "Emerald", value: "#30D158" },
  { name: "Coral", value: "#FF6482" },
];

const SWARM_AGENTS = [
  { name: "Scout", color: "#9F7AEA", text: "#ffffff" },
  { name: "Docs", color: "#30D158", text: "#052e16" },
  { name: "Review", color: "#FF9F0A", text: "#1c1917" },
  { name: "Debug", color: "#FF453A", text: "#ffffff" },
  { name: "Design", color: "#FF6482", text: "#ffffff" },
  { name: "Perf", color: "#64D2FF", text: "#082f49" },
  { name: "Guard", color: "#FFD60A", text: "#1c1917" },
  { name: "Test", color: "#32D74B", text: "#052e16" },
  { name: "Synth", color: "#BF5AF2", text: "#ffffff" },
];

const SHORTCUT_OPTIONS = [
  { label: "Alt + Space (Default)", value: "Alt+Space" },
  { label: "Ctrl + Space", value: "CommandOrControl+Space" },
  { label: "Alt + Shift + Space", value: "Alt+Shift+Space" },
];

const VOICE_LANGS = [
  { code: "id", label: "Indonesia (ID)" },
  { code: "en", label: "English (EN)" },
  { code: "zh", label: "Mandarin (ZH)" },
  { code: "tl", label: "Tagalog (TL)" },
];

function contrastOnHex(hex: string): string {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) return "#ffffff";
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  const lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return lum > 0.62 ? "#0f172a" : "#ffffff";
}

function TabIcon({ id }: { id: TabId }) {
  switch (id) {
    case "general":
      return (
        <svg viewBox="0 0 18 18" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="9" cy="9" r="2.6" />
          <path d="M9 2.2v1.6M9 14.2v1.6M2.2 9h1.6M14.2 9h1.6M4.2 4.2l1.1 1.1M12.7 12.7l1.1 1.1M13.8 4.2l-1.1 1.1M5.3 12.7l-1.1 1.1" />
        </svg>
      );
    case "providers":
      return (
        <svg viewBox="0 0 18 18" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
          <rect x="4" y="4" width="10" height="10" rx="2" />
          <rect x="7" y="7" width="4" height="4" rx="0.8" />
          <path d="M7 1.8v2.2M11 1.8v2.2M7 14v2.2M11 14v2.2M1.8 7h2.2M1.8 11h2.2M14 7h2.2M14 11h2.2" />
        </svg>
      );
    case "screen_voice":
      return (
        <svg viewBox="0 0 18 18" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
          <rect x="2" y="3" width="14" height="9.5" rx="2" />
          <path d="M6.5 15.2h5M9 12.5v2.7" />
          <path d="M9 5.5v4.5M7 6.8v2M11 6.8v2" />
        </svg>
      );
    case "privacy":
      return (
        <svg viewBox="0 0 18 18" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
          <path d="M9 2 3.5 4.2v4.3c0 3.7 2.4 6.5 5.5 7.5 3.1-1 5.5-3.8 5.5-7.5V4.2L9 2Z" />
          <path d="m6.8 9 1.6 1.6 3.1-3.3" />
        </svg>
      );
  }
}

function Toggle({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  hint?: string;
}) {
  return (
    <div className="flex items-center justify-between gap-4 py-2.5">
      <div>
        <div className="text-[13px] font-medium">{label}</div>
        {hint && <div className="orion-muted text-[11px] mt-0.5 leading-snug">{hint}</div>}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        onClick={() => onChange(!checked)}
        className="w-10 h-6 rounded-full p-0.5 transition-[background-color,box-shadow] shrink-0 cursor-pointer border-0"
        style={{
          background: checked ? "var(--ui-success)" : "var(--ui-switch-off)",
          boxShadow: checked
            ? "0 2px 8px rgba(16, 185, 129, 0.30)"
            : "inset 0 1px 2px rgba(0, 0, 0, 0.16)",
        }}
      >
        <span
          className={`block w-5 h-5 rounded-full transition-transform ${
            checked ? "translate-x-4" : "translate-x-0"
          }`}
          style={{
            background: "#ffffff",
            boxShadow: "0 1px 3px rgba(0, 0, 0, 0.28)",
          }}
        />
      </button>
    </div>
  );
}

function SpecTile({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div
      className="px-2.5 py-2 rounded-lg min-w-0"
      style={{
        background: "var(--ui-input)",
        border: "1px solid var(--ui-border)",
      }}
    >
      <div className="orion-tertiary text-[9.5px] uppercase tracking-wider font-semibold">
        {label}
      </div>
      <div className="text-[11.5px] font-semibold truncate mt-0.5" title={value}>
        {value}
      </div>
      {sub && (
        <div className="orion-muted text-[10px] truncate" title={sub}>
          {sub}
        </div>
      )}
    </div>
  );
}

export function SettingsApp() {
  const [tab, setTab] = useState<TabId>("general");
  const [loading, setLoading] = useState(true);
  const [prefs, setPrefs] = useState<OrionPreferences | null>(null);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [selectedId, setSelectedId] = useState("gemini");
  const [addingCustom, setAddingCustom] = useState(false);
  const [customName, setCustomName] = useState("");
  const [customKind, setCustomKind] = useState<ProviderConfig["kind"]>("openai_compat");
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [editModel, setEditModel] = useState("");
  const [editFastModel, setEditFastModel] = useState("");
  const [editBaseUrl, setEditBaseUrl] = useState("");
  const [shortcutError, setShortcutError] = useState<string | null>(null);
  const [confirmClearDb, setConfirmClearDb] = useState(false);
  const [sensitiveAppsDraft, setSensitiveAppsDraft] = useState("");
  const [piiSample, setPiiSample] = useState("");
  const [piiPreview, setPiiPreview] = useState<string | null>(null);
  const [screenPreview, setScreenPreview] = useState<ScreenPreviewResult | null>(null);
  const [loadingScreenPreview, setLoadingScreenPreview] = useState(false);
  const [usageRows, setUsageRows] = useState<DailyUsageRow[]>([]);
  const [auditLogs, setAuditLogs] = useState<ActionAuditRow[]>([]);
  const [auditQuery, setAuditQuery] = useState("");
  const [memories, setMemories] = useState<UserMemoryRow[]>([]);
  const [memoryDraft, setMemoryDraft] = useState("");
  const [discovery, setDiscovery] = useState<LocalAiDiscoveryReport | null>(null);
  const [scanningLocal, setScanningLocal] = useState(false);
  const [notice, setNotice] = useState<{ kind: "ok" | "err" | "info"; text: string } | null>(null);

  async function runLocalScan() {
    setScanningLocal(true);
    try {
      const report = await orionIpc.discoverLocalAi();
      setDiscovery(report);
    } catch {
      // Non-fatal; user can retry scan.
    } finally {
      setScanningLocal(false);
    }
  }

  async function refreshAll() {
    setLoading(true);
    const [pRes, listRes, snapRes, usageRes, logsRes, memRes] = await Promise.allSettled([
      orionIpc.getPreferences(),
      orionIpc.listProviderConfigs(),
      orionIpc.getAppState(),
      orionIpc.getDailyUsage(),
      orionIpc.listActionLogs(undefined, 50),
      orionIpc.listMemories(),
    ]);

    if (pRes.status === "fulfilled") {
      setPrefs(pRes.value);
      setSensitiveAppsDraft(pRes.value.sensitive_apps.join(", "));
      applyTheme(pRes.value.theme);
    } else {
      setNotice({ kind: "err", text: `Gagal memuat preferensi: ${String(pRes.reason)}` });
    }

    if (listRes.status === "fulfilled") {
      const list = listRes.value;
      setProviders(list);
      const active = list.find((item) => item.id === selectedId) ?? list[0];
      if (active) {
        setSelectedId(active.id);
        setEditModel(active.model);
        setEditFastModel(active.fast_model ?? "");
        setEditBaseUrl(active.base_url);
      }
    }

    if (snapRes.status === "fulfilled") {
      setShortcutError(snapRes.value.shortcut_error ?? null);
    }

    if (usageRes.status === "fulfilled") {
      setUsageRows(usageRes.value);
    }
    if (logsRes.status === "fulfilled") {
      setAuditLogs(logsRes.value);
    }
    if (memRes.status === "fulfilled") {
      setMemories(memRes.value);
    }
    setLoading(false);
  }

  useEffect(() => {
    void refreshAll();
    void runLocalScan();
    const unlistenPromise = onPreferencesUpdated((next) => {
      setPrefs(next);
      applyTheme(next.theme);
    });
    return () => {
      void unlistenPromise.then((fn) => fn());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const currentProvider = providers.find((p) => p.id === selectedId);

  function selectProvider(p: ProviderConfig) {
    setAddingCustom(false);
    setSelectedId(p.id);
    setEditModel(p.model);
    setEditFastModel(p.fast_model ?? "");
    setEditBaseUrl(p.base_url);
    setApiKeyInput("");
    setNotice(null);
  }

  async function handleCreateCustomProvider() {
    const cleanName = customName.trim();
    if (!cleanName || !editBaseUrl.trim() || !editModel.trim()) {
      setNotice({ kind: "err", text: "Nama, Base URL, dan Model Utama wajib diisi." });
      return;
    }
    const slug = cleanName
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    const newId = `custom-${slug || Date.now()}`;
    try {
      const list = await orionIpc.saveProviderConfig({
        id: newId,
        label: cleanName,
        kind: customKind,
        base_url: editBaseUrl.trim(),
        model: editModel.trim(),
        fast_model: editFastModel.trim() || null,
      });
      if (customKind !== "ollama" && apiKeyInput.trim()) {
        await orionIpc.saveApiKey(newId, apiKeyInput.trim());
        setApiKeyInput("");
      }
      setProviders(list);
      setAddingCustom(false);
      setSelectedId(newId);
      setNotice({ kind: "ok", text: `Custom provider '${cleanName}' ditambahkan.` });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  async function handleDeleteProvider(id: string) {
    try {
      const list = await orionIpc.deleteProviderConfig(id);
      setProviders(list);
      if (list[0]) selectProvider(list[0]);
      setNotice({ kind: "ok", text: "Provider kustom dihapus." });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  async function savePrefs(patch: Partial<OrionPreferences>) {
    if (!prefs) return;
    const next = { ...prefs, ...patch };
    try {
      const saved = await orionIpc.updatePreferences(next);
      setPrefs(saved);
      applyTheme(saved.theme);
      if (patch.shortcut) {
        const snap = await orionIpc.getAppState();
        setShortcutError(snap.shortcut_error ?? null);
      }
      setNotice({ kind: "ok", text: "Pengaturan disimpan." });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  async function handleSaveProviderMeta() {
    if (!currentProvider) return;
    try {
      const list = await orionIpc.saveProviderConfig({
        id: currentProvider.id,
        label: currentProvider.label,
        kind: currentProvider.kind,
        base_url: editBaseUrl.trim() || currentProvider.base_url,
        model: editModel.trim() || currentProvider.model,
        fast_model: editFastModel.trim() || null,
      });
      setProviders(list);
      setNotice({ kind: "ok", text: `Konfigurasi ${currentProvider.label} diperbarui.` });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  async function handleSaveKey() {
    if (!apiKeyInput.trim()) return;
    setNotice({ kind: "info", text: "Menyimpan ke Windows Credential Manager…" });
    try {
      const masked = await orionIpc.saveApiKey(selectedId, apiKeyInput.trim());
      setApiKeyInput("");
      await refreshAll();
      setNotice({ kind: "ok", text: `API Key tersimpan aman (${masked}).` });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  async function handleDeleteKey() {
    try {
      await orionIpc.deleteApiKey(selectedId);
      await refreshAll();
      setNotice({ kind: "ok", text: "API Key dihapus dari OS Keychain." });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  async function handleTest() {
    setNotice({ kind: "info", text: "Menguji koneksi provider…" });
    try {
      const msg = await orionIpc.testProviderConnection(selectedId);
      setNotice({ kind: "ok", text: `✓ ${msg}` });
    } catch (err) {
      setNotice({ kind: "err", text: `✗ ${String(err)}` });
    }
  }

  async function handleSetActiveProvider() {
    try {
      await orionIpc.setActiveProvider(selectedId);
      if (prefs) setPrefs({ ...prefs, active_provider_id: selectedId });
      setNotice({
        kind: "ok",
        text: `${currentProvider?.label ?? selectedId} dijadikan provider aktif.`,
      });
    } catch (err) {
      setNotice({ kind: "err", text: String(err) });
    }
  }

  function toggleVoiceLang(code: string) {
    if (!prefs) return;
    const has = prefs.voice_languages.includes(code);
    const next = has
      ? prefs.voice_languages.filter((c) => c !== code)
      : [...prefs.voice_languages, code];
    if (next.length === 0) return;
    void savePrefs({ voice_languages: next });
  }

  const navItems: { id: TabId; label: string; hint: string }[] = [
    { id: "general", label: "General", hint: "Startup & Kursor" },
    { id: "providers", label: "AI Providers", hint: "BYOK & Lokal" },
    { id: "screen_voice", label: "Screen & Voice", hint: "Smart Debounce" },
    { id: "privacy", label: "Privacy & Snooze", hint: "Guard & SQLite" },
  ];

  const activeProviderLabel =
    providers.find((p) => p.id === prefs?.active_provider_id)?.label ??
    prefs?.active_provider_id ??
    "—";

  const noticeStyle: Record<"ok" | "err" | "info", { background: string; borderColor: string; color: string }> = {
    ok: {
      background: "var(--ui-success-soft)",
      borderColor: "var(--ui-success-border)",
      color: "var(--ui-success-text)",
    },
    err: {
      background: "var(--ui-danger-soft)",
      borderColor: "var(--ui-danger-border)",
      color: "var(--ui-danger-text)",
    },
    info: {
      background: "var(--ui-accent-soft)",
      borderColor: "var(--ui-accent-border)",
      color: "var(--ui-accent-text)",
    },
  };

  function renderSectionHeader(title: string, desc: string, extra?: ReactNode) {
    return (
      <header className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-[16px] font-semibold m-0 tracking-tight">{title}</h2>
          <p className="orion-muted text-xs mt-1 mb-0">{desc}</p>
        </div>
        {extra}
      </header>
    );
  }

  return (
    <div className="orion-shell h-screen w-screen flex flex-col overflow-hidden select-none">
      {/* Sleek macOS-style draggable titlebar */}
      <div
        data-tauri-drag-region
        className="orion-titlebar h-11 shrink-0 px-3.5 flex items-center justify-between"
      >
        <div data-tauri-drag-region className="flex items-center gap-2 text-xs font-semibold tracking-tight">
          <span className="orion-orb w-2.5 h-2.5 rounded-full" />
          <span>Orion Settings</span>
          <span
            className="text-[10px] font-medium px-1.5 py-0.5 rounded-full"
            style={{
              background: "var(--ui-accent-soft)",
              color: "var(--ui-accent-text)",
              border: "1px solid var(--ui-accent-border)",
            }}
          >
            {activeProviderLabel}
          </span>
        </div>
        <button
          type="button"
          onClick={() => void orionIpc.closeSettingsWindow()}
          className="orion-icon-btn text-base leading-none"
          title="Tutup & bebaskan RAM"
          aria-label="Close settings"
        >
          ×
        </button>
      </div>

      <div className="flex-1 flex overflow-hidden">
        <aside className="orion-sidebar w-[198px] shrink-0 p-3 flex flex-col justify-between">
          <nav className="flex flex-col gap-1" aria-label="Menu pengaturan">
            {navItems.map((item) => {
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    setTab(item.id);
                    setNotice(null);
                  }}
                  className="text-left px-2.5 py-2 rounded-xl transition-[background-color,border-color,color] cursor-pointer flex items-center gap-2.5"
                  style={{
                    background: active ? "var(--ui-accent-soft)" : "transparent",
                    border: `1px solid ${active ? "var(--ui-accent-border)" : "transparent"}`,
                    color: active ? "var(--ui-accent-text)" : "var(--orion-text-secondary)",
                  }}
                >
                  <span
                    className="w-7 h-7 rounded-lg inline-flex items-center justify-center shrink-0"
                    style={{
                      background: active ? "var(--ui-accent-grad)" : "var(--ui-card)",
                      color: active ? "var(--ui-bg-solid)" : "var(--orion-text-secondary)",
                      border: active ? "none" : "1px solid var(--ui-border)",
                    }}
                  >
                    <TabIcon id={item.id} />
                  </span>
                  <div className="min-w-0">
                    <div
                      className="text-[12px] leading-tight truncate"
                      style={{
                        fontWeight: active ? 600 : 500,
                        color: active ? "var(--orion-text-primary)" : "inherit",
                      }}
                    >
                      {item.label}
                    </div>
                    <div className="orion-tertiary text-[10px] truncate mt-0.5">{item.hint}</div>
                  </div>
                </button>
              );
            })}
          </nav>

          <div
            className="px-2.5 py-2 rounded-xl flex items-center justify-between gap-2"
            style={{
              background: "var(--ui-card)",
              border: "1px solid var(--ui-border)",
            }}
          >
            <span className="text-[10.5px] font-semibold tracking-tight">Orion 5.0 OMEGA</span>
            <span className="orion-tertiary text-[9.5px] font-mono">
              {prefs?.theme ?? "auto"}
            </span>
          </div>
        </aside>

        <main className="orion-scroll flex-1 p-5 overflow-y-auto flex flex-col gap-4">
          {loading && !prefs && (
            <div className="orion-muted text-xs py-12 text-center">
              Memuat pengaturan Orion…
            </div>
          )}

          {notice && (
            <div
              className="text-xs px-3 py-2 rounded-xl border flex items-center justify-between gap-2"
              style={noticeStyle[notice.kind]}
            >
              <span>{notice.text}</span>
              <button
                type="button"
                onClick={() => setNotice(null)}
                className="opacity-70 hover:opacity-100 cursor-pointer text-sm leading-none border-0 bg-transparent"
                style={{ color: "inherit" }}
                aria-label="Tutup notifikasi"
              >
                ×
              </button>
            </div>
          )}

          {tab === "general" && prefs && (
            <div className="flex flex-col gap-4">
              {renderSectionHeader(
                "Command Console · General",
                "Kontrol ORION OMEGA, Swarm 10 Agen Otonom, shortcut global, Dynamic Notch, dan tampilan eksekutif.",
              )}

              <section className="orion-card-accent p-4 flex items-center justify-between gap-4">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-[13.5px] font-bold tracking-tight">
                      ORION OMEGA (Mode Otonom Penuh)
                    </span>
                    <span
                      className="text-[9.5px] font-bold uppercase tracking-wider px-2 py-0.5 rounded-full"
                      style={
                        prefs.agent_mode === "takeover" &&
                        prefs.full_access_mode &&
                        !prefs.confirm_dangerous_actions
                          ? { background: "#f59e0b", color: "#090a0d" }
                          : { background: "var(--ui-card)", color: "var(--orion-text-secondary)" }
                      }
                    >
                      {prefs.agent_mode === "takeover" &&
                      prefs.full_access_mode &&
                      !prefs.confirm_dangerous_actions
                        ? "AKTIF"
                        : "STANDBY"}
                    </span>
                  </div>
                  <p className="orion-muted text-[11px] mt-1 mb-0 leading-relaxed">
                    39 tool nyata · Swarm 10 agen paralel + sub-agen ber-tool (Web, Kode, VS Code, Office, Python/Node/PS, Musik/Spotify + Lirik, Wallhaven 4K, Snap Window) · 18 putaran ReAct. Proteksi anti-brick, vault browser, dan Emergency Stop (Ctrl+Alt+O / Esc 2×) tetap terkunci permanen.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    const active =
                      prefs.agent_mode === "takeover" &&
                      Boolean(prefs.full_access_mode) &&
                      !prefs.confirm_dangerous_actions;
                    void orionIpc
                      .setOmegaMode(!active)
                      .then(() =>
                        setNotice({
                          kind: "ok",
                          text: !active
                            ? "ORION OMEGA diaktifkan (10 Agen · 39 Tool · Auto-Execute)."
                            : "Kembali ke Mode Aman (Assist).",
                        }),
                      )
                      .catch((e) => setNotice({ kind: "err", text: String(e) }));
                  }}
                  className={`orion-btn shrink-0 !px-3.5 !py-2 !text-[11.5px] !font-bold ${
                    prefs.agent_mode === "takeover" &&
                    prefs.full_access_mode &&
                    !prefs.confirm_dangerous_actions
                      ? "orion-btn-danger"
                      : "orion-omega-active"
                  }`}
                >
                  {prefs.agent_mode === "takeover" &&
                  prefs.full_access_mode &&
                  !prefs.confirm_dangerous_actions
                    ? "Matikan OMEGA"
                    : "Aktifkan OMEGA"}
                </button>
              </section>

              <section className="orion-card px-4 py-1.5">
                <Toggle
                  label="Auto-Start saat Login"
                  hint="Jalankan Orion diam-diam di System Tray saat laptop dinyalakan."
                  checked={prefs.auto_start}
                  onChange={(v) => void savePrefs({ auto_start: v })}
                />
                <div className="border-t orion-divider">
                  <Toggle
                    label='Animasi Welcome "hello"'
                    hint="Tampilkan sambutan ala macOS 2,8 detik saat startup lalu destroy dari RAM."
                    checked={prefs.show_hello_on_startup}
                    onChange={(v) => void savePrefs({ show_hello_on_startup: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Double-tap Ctrl (Bebas Konflik Windows)"
                    hint="Ketuk tombol Ctrl kiri/kanan 2x cepat untuk buka/tutup Pill — tidak mengganggu Ctrl+C/V/S."
                    checked={prefs.double_ctrl_enabled}
                    onChange={(v) => void savePrefs({ double_ctrl_enabled: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="AI Companion Cursor (2 Kursor di Layar)"
                    hint="Kursor multiplayer click-through bernama Orion berdampingan dengan mouse aslimu."
                    checked={prefs.ai_cursor_enabled}
                    onChange={(v) => void savePrefs({ ai_cursor_enabled: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Kursor Orion Aktif & Inisiatif"
                    hint="Kursor Orion berpatroli halus di tepi layar dan menawarkan rekomendasi sesuai aplikasi yang sedang dibuka."
                    checked={prefs.proactive_cursor_enabled ?? true}
                    onChange={(v) => void savePrefs({ proactive_cursor_enabled: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Konfirmasi Aksi Berbahaya"
                    hint="Minta persetujuan di Pill sebelum menjalankan perintah terminal, menulis file, atau menutup jendela."
                    checked={prefs.confirm_dangerous_actions ?? true}
                    onChange={(v) => void savePrefs({ confirm_dangerous_actions: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Loop Otonom Multi-Putaran (Orion Visual ReAct)"
                    hint="Orion melihat hasil & screenshot terbaru, mengeksekusi Swarm Paralel 10 agen, dan mengoreksi diri sampai selesai (maks. 20 putaran / 300d)."
                    checked={prefs.autonomous_loop_enabled ?? true}
                    onChange={(v) => void savePrefs({ autonomous_loop_enabled: v })}
                  />
                  {(prefs.autonomous_loop_enabled ?? true) && (
                    <div className="flex items-center justify-between gap-3 pb-3 pt-1">
                      <span className="orion-muted text-[11px]">
                        Batas Maks. Putaran ReAct per tugas
                      </span>
                      <div className="flex items-center gap-2">
                        <input
                          type="range"
                          min={1}
                          max={20}
                          value={prefs.max_agent_steps ?? 10}
                          onChange={(e) =>
                            void savePrefs({ max_agent_steps: Number(e.target.value) })
                          }
                          className="w-28"
                        />
                        <span className="text-[11.5px] font-semibold tabular-nums w-8 text-right">
                          {prefs.max_agent_steps ?? 12}x
                        </span>
                      </div>
                    </div>
                  )}
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Mode Akses Penuh Desktop (Eksperimen Pribadi)"
                    hint="Membuka akses baca/tulis/eksekusi ke .env, folder sistem, script (.ps1/.bat/.cmd), dan perintah seperti curl. Tetap mengunci anti-brick (format/diskpart/bcdedit), vault password browser, orion_settings.json, serta Ctrl+Alt+O / Esc 2x."
                    checked={prefs.full_access_mode ?? false}
                    onChange={(v) => void savePrefs({ full_access_mode: v })}
                  />
                  {(prefs.full_access_mode ?? false) && (
                    <div
                      className="mb-2.5 px-2.5 py-1.5 rounded-lg text-[10.5px] border"
                      style={{
                        background: "var(--ui-warn-soft)",
                        borderColor: "var(--ui-warn-border)",
                        color: "var(--ui-warn-text)",
                      }}
                    >
                      Peringatan: Mode Akses Penuh aktif. Gunakan hanya untuk eksperimen pribadi, dan tetap aktifkan Konfirmasi Aksi Berbahaya bila tidak ingin eksekusi terminal otomatis.
                    </div>
                  )}
                </div>
                <div className="border-t orion-divider py-3 flex flex-col gap-2">
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <div className="text-[13px] font-medium">Mode Kerja Orion (Co-Pilot)</div>
                      <div className="orion-muted text-[11px]">
                        Watch: hanya saran · Assist: tunggu kamu idle 3d · Takeover: kontrol penuh + border (Ctrl+Alt+O Stop)
                      </div>
                    </div>
                  </div>
                  <div className="grid grid-cols-3 gap-2">
                    {(
                      [
                        { id: "watch", label: "Watch (Saran)" },
                        { id: "assist", label: "Assist (Default)" },
                        { id: "takeover", label: "Takeover (Penuh)" },
                      ] as { id: AgentMode; label: string }[]
                    ).map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() =>
                          void orionIpc.setAgentMode(m.id).then(() => void refreshAll())
                        }
                        className={`orion-chip justify-center py-2 ${
                          (prefs.agent_mode ?? "assist") === m.id ? "orion-chip-active" : ""
                        }`}
                      >
                        {m.label}
                      </button>
                    ))}
                  </div>
                </div>
              </section>

              <section className="orion-card p-4 flex flex-col gap-2.5">
                <div className="text-[13px] font-medium">Memori Pribadi Orion (Transparan)</div>
                <div className="orion-muted text-[11px]">
                  Simpan preferensi agar Orion ingat (mis. folder tugas, browser favorit). Kamu bisa melihat &amp; menghapus kapan saja.
                </div>
                <div className="flex gap-2">
                  <input
                    value={memoryDraft}
                    onChange={(e) => setMemoryDraft(e.target.value)}
                    placeholder="Contoh: Folder tugas di D:\Kuliah, gaya bahasa ringkas"
                    className="orion-input flex-1"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      if (!memoryDraft.trim()) return;
                      void orionIpc.addMemory(memoryDraft.trim()).then((row) => {
                        setMemories((prev) => [row, ...prev]);
                        setMemoryDraft("");
                        setNotice({ kind: "ok", text: "Memori ditambahkan." });
                      });
                    }}
                    className="orion-btn orion-btn-primary shrink-0"
                  >
                    Simpan
                  </button>
                </div>
                {memories.length > 0 && (
                  <div className="flex flex-col gap-1.5 pt-1">
                    {memories.map((m) => (
                      <div
                        key={m.id}
                        className="flex items-center justify-between gap-2 text-xs px-2.5 py-1.5 rounded-lg border"
                        style={{ background: "var(--ui-input)", borderColor: "var(--ui-border)" }}
                      >
                        <span className="truncate">{m.content}</span>
                        <button
                          type="button"
                          onClick={() =>
                            void orionIpc.deleteMemory(m.id).then(() =>
                              setMemories((prev) => prev.filter((x) => x.id !== m.id)),
                            )
                          }
                          className="orion-btn orion-btn-danger !py-0.5 !px-2 !text-[10px] shrink-0"
                        >
                          Hapus
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </section>

              <section className="orion-card p-4 flex flex-col gap-3.5">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[13px] font-medium">Warna Kursor Orion</div>
                    <div className="orion-muted text-[11px]">
                      Pilih warna aksen kursor AI &amp; name tag Orion.
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    {CURSOR_COLORS.map((c) => {
                      const selected = prefs.cursor_color.toLowerCase() === c.value.toLowerCase();
                      return (
                        <button
                          key={c.value}
                          type="button"
                          onClick={() => void savePrefs({ cursor_color: c.value })}
                          title={c.name}
                          className="w-5 h-5 rounded-full transition-transform cursor-pointer border-0"
                          style={{
                            background: c.value,
                            transform: selected ? "scale(1.16)" : "scale(1)",
                            opacity: selected ? 1 : 0.78,
                            boxShadow: selected
                              ? "0 0 0 2px var(--ui-bg-solid), 0 0 0 4px var(--orion-accent)"
                              : "inset 0 1px 1px rgba(255,255,255,0.35)",
                          }}
                        />
                      );
                    })}
                  </div>
                </div>

                <div className="border-t orion-divider pt-3 flex flex-col gap-2.5">
                  <div className="flex items-center justify-between text-xs gap-2">
                    <div>
                      <span className="font-medium">Jumlah Kursor AI (Multi-Cursor Swarm)</span>
                      <div className="orion-muted text-[11px]">
                        Default 1 kursor agar tenang; geser hingga 10 kursor AI serentak.
                      </div>
                    </div>
                    <span
                      className="font-mono text-xs font-semibold px-2 py-0.5 rounded-full shrink-0"
                      style={{
                        background: "var(--ui-accent-soft)",
                        color: "var(--ui-accent-text)",
                        border: "1px solid var(--ui-accent-border)",
                      }}
                    >
                      {prefs.max_ai_cursors ?? 1} / 10
                    </span>
                  </div>
                  <input
                    type="range"
                    min={1}
                    max={10}
                    step={1}
                    value={prefs.max_ai_cursors ?? 1}
                    onChange={(e) => {
                      const count = Number(e.target.value);
                      setPrefs({ ...prefs, max_ai_cursors: count });
                      void orionIpc.setMaxAiCursors(count);
                    }}
                    className="orion-range"
                  />
                  <div className="flex flex-wrap gap-1.5">
                    {[
                      {
                        name: "Orion",
                        color: prefs.cursor_color,
                        text: contrastOnHex(prefs.cursor_color),
                      },
                      ...SWARM_AGENTS,
                    ]
                      .slice(0, Math.max(1, Math.min(10, prefs.max_ai_cursors ?? 1)))
                      .map((a) => (
                        <span
                          key={a.name}
                          className="px-2 py-0.5 rounded-full text-[10px] font-semibold"
                          style={{
                            background: a.color,
                            color: a.text,
                            boxShadow: "0 1px 3px rgba(0, 0, 0, 0.16)",
                          }}
                        >
                          {a.name}
                        </span>
                      ))}
                  </div>
                </div>

                <div className="flex flex-wrap gap-2 pt-0.5">
                  <button
                    type="button"
                    onClick={() => void orionIpc.demoAiCursor()}
                    className="orion-btn orion-btn-soft"
                  >
                    Tes Gerak AI Cursor
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void orionIpc.demoCursorSwarm(Math.max(2, prefs.max_ai_cursors ?? 10))
                    }
                    className="orion-btn orion-btn-violet"
                  >
                    Tes Swarm ({Math.max(2, prefs.max_ai_cursors ?? 10)} Kursor)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void orionIpc.clearExtraCursors();
                      setPrefs({ ...prefs, max_ai_cursors: 1 });
                    }}
                    className="orion-btn"
                  >
                    Reset 1 Kursor
                  </button>
                  <button
                    type="button"
                    onClick={() => void orionIpc.triggerTestProactiveToast()}
                    className="orion-btn"
                  >
                    Tes Proactive Toast
                  </button>
                  <button
                    type="button"
                    onClick={() => void orionIpc.openOnboardingWindow()}
                    className="orion-btn"
                  >
                    Jalankan Onboarding
                  </button>
                </div>
              </section>

              <section className="orion-card p-4 grid grid-cols-2 gap-3">
                {shortcutError && (
                  <div
                    className="col-span-2 text-xs px-3 py-2.5 rounded-xl flex flex-col gap-2"
                    style={{
                      background: "var(--ui-warn-soft)",
                      border: "1px solid var(--ui-warn-border)",
                      color: "var(--ui-warn-text)",
                    }}
                  >
                    <span className="inline-flex items-center gap-1.5">
                      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" className="shrink-0">
                        <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" />
                        <path d="M12 9v4" />
                        <path d="M12 17h.01" />
                      </svg>
                      <span>{shortcutError}</span>
                    </span>
                    <div className="flex gap-2">
                      <button
                        type="button"
                        onClick={() => void savePrefs({ shortcut: "CommandOrControl+Space" })}
                        className="orion-btn text-[11px] py-1 px-2.5"
                      >
                        Pakai Ctrl + Space
                      </button>
                      <button
                        type="button"
                        onClick={() => void savePrefs({ shortcut: "Alt+Shift+Space" })}
                        className="orion-btn text-[11px] py-1 px-2.5"
                      >
                        Pakai Alt + Shift + Space
                      </button>
                    </div>
                  </div>
                )}

                <label className="flex flex-col gap-1 text-xs">
                  <span className="orion-muted">Global Shortcut Pill</span>
                  <select
                    value={prefs.shortcut}
                    onChange={(e) => void savePrefs({ shortcut: e.target.value })}
                    className="orion-input"
                  >
                    {SHORTCUT_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="flex flex-col gap-1 text-xs">
                  <span className="orion-muted">Posisi Orion Notch</span>
                  <select
                    value={prefs.dot_position}
                    onChange={(e) =>
                      void savePrefs({ dot_position: e.target.value as DotPosition })
                    }
                    className="orion-input"
                  >
                    <option value="top_center">Atas Tengah</option>
                    <option value="top_left">Pojok Kiri Atas</option>
                    <option value="top_right">Pojok Kanan Atas</option>
                  </select>
                </label>

                <label className="flex flex-col gap-1 text-xs col-span-2">
                  <span className="orion-muted">Tema Tampilan</span>
                  <div className="grid grid-cols-3 gap-2">
                    {(
                      [
                        { id: "auto", label: "Auto (OS)" },
                        { id: "dark", label: "Dark · Obsidian" },
                        { id: "light", label: "Light · Alabaster" },
                      ] as { id: ThemeMode; label: string }[]
                    ).map((t) => (
                      <button
                        key={t.id}
                        type="button"
                        onClick={() => void savePrefs({ theme: t.id })}
                        className={`orion-chip justify-center py-2 ${
                          prefs.theme === t.id ? "orion-chip-active" : ""
                        }`}
                      >
                        {t.label}
                      </button>
                    ))}
                  </div>
                </label>
              </section>
            </div>
          )}

          {tab === "providers" && (
            <div className="flex flex-col gap-4">
              {renderSectionHeader(
                "AI Providers (BYOK & Lokal Otomatis)",
                "API Key disimpan aman di Windows Credential Manager — atau pakai AI lokal yang terdeteksi otomatis di komputermu.",
              )}

              <section className="orion-card-accent p-3.5 flex flex-col gap-3">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <div className="text-[12.5px] font-semibold">
                      Komputer &amp; AI Lokal (Auto-Discovery)
                    </div>
                    <div className="orion-muted text-[11px]">
                      {discovery
                        ? `Rekomendasi ukuran lokal: ${discovery.system.recommended_local_tier}`
                        : "Memindai spesifikasi komputer & server AI lokal…"}
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={scanningLocal}
                    onClick={() => void runLocalScan()}
                    className="orion-btn text-[11px] py-1 px-2.5 shrink-0"
                  >
                    {scanningLocal ? "Memindai…" : "Scan Ulang"}
                  </button>
                </div>

                {discovery && (
                  <>
                    <div className="grid grid-cols-5 gap-2">
                      <SpecTile
                        label="OS"
                        value={discovery.system.os_name}
                        sub={discovery.system.arch}
                      />
                      <SpecTile
                        label="CPU"
                        value={`${discovery.system.cpu_cores} Core`}
                        sub={discovery.system.cpu_brand}
                      />
                      <SpecTile
                        label="RAM"
                        value={`${discovery.system.total_ram_gb} GB`}
                        sub={`${discovery.system.available_ram_gb} GB kosong`}
                      />
                      <SpecTile
                        label="Disk"
                        value={`${discovery.system.disk_free_gb} GB free`}
                        sub={`dari ${discovery.system.disk_total_gb} GB`}
                      />
                      <SpecTile
                        label="GPU"
                        value={discovery.system.gpu_name || "Terintegrasi"}
                        sub={discovery.system.recommended_model}
                      />
                    </div>

                    <div className="text-[11px] flex items-center gap-1.5" style={{ color: "var(--ui-success-text)" }}>
                      <span>Rekomendasi model lokal:</span>
                      <code
                        className="px-1.5 py-0.5 rounded font-mono text-[10.5px] font-semibold"
                        style={{
                          background: "var(--ui-success-soft)",
                          border: "1px solid var(--ui-success-border)",
                          color: "var(--ui-success-text)",
                        }}
                      >
                        {discovery.system.recommended_model}
                      </code>
                    </div>

                    <div className="grid grid-cols-1 gap-1.5">
                      {discovery.local_ais
                        .filter((ai) => ai.running || ai.installed_on_disk)
                        .map((ai) => {
                          const firstModel =
                            ai.models[0]?.name || discovery.system.recommended_model;
                          return (
                            <div
                              key={ai.id}
                              className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl text-xs"
                              style={{
                                background: "var(--ui-input)",
                                border: "1px solid var(--ui-border)",
                              }}
                            >
                              <div className="min-w-0">
                                <div className="font-semibold flex items-center gap-1.5">
                                  <span
                                    className="w-2 h-2 rounded-full shrink-0"
                                    style={{
                                      background: ai.running
                                        ? "var(--ui-success)"
                                        : "var(--ui-warn)",
                                    }}
                                  />
                                  <span>{ai.label}</span>
                                  <span
                                    className="text-[10px] font-medium px-1.5 py-0.5 rounded-full"
                                    style={{
                                      background: ai.running
                                        ? "var(--ui-success-soft)"
                                        : "var(--ui-warn-soft)",
                                      color: ai.running
                                        ? "var(--ui-success-text)"
                                        : "var(--ui-warn-text)",
                                    }}
                                  >
                                    {ai.running ? "Running" : "Terpasang"}
                                  </span>
                                </div>
                                <div className="orion-muted text-[10.5px] truncate mt-0.5">
                                  {ai.models.length > 0
                                    ? `Model: ${ai.models
                                        .map((m) =>
                                          m.size_gb ? `${m.name} (${m.size_gb}GB)` : m.name,
                                        )
                                        .join(", ")}`
                                    : ai.install_hint}
                                </div>
                              </div>
                              <button
                                type="button"
                                onClick={() => {
                                  void orionIpc
                                    .activateDiscoveredLocalAi({
                                      providerId: ai.id,
                                      label: ai.label,
                                      baseUrl: ai.base_url,
                                      model: firstModel,
                                    })
                                    .then(() => {
                                      void refreshAll();
                                      setNotice({
                                        kind: "ok",
                                        text: `${ai.label} (${firstModel}) dijadikan otak Orion.`,
                                      });
                                    });
                                }}
                                className="orion-btn orion-btn-success text-[10.5px] py-1 px-2.5 shrink-0"
                              >
                                Pakai Otak Ini
                              </button>
                            </div>
                          );
                        })}
                      {discovery.local_ais.every((a) => !a.running && !a.installed_on_disk) && (
                        <div className="orion-muted text-[11px]">
                          Belum ada server AI lokal yang terdeteksi. Install{" "}
                          <strong>Ollama / LM Studio</strong> untuk model offline, atau pilih cloud provider BYOK di bawah.
                        </div>
                      )}
                    </div>
                  </>
                )}
              </section>

              <div className="flex flex-wrap gap-1.5">
                {providers.map((p) => {
                  const isActive = prefs?.active_provider_id === p.id;
                  const isSelected = !addingCustom && selectedId === p.id;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => selectProvider(p)}
                      className={`orion-chip ${isSelected ? "orion-chip-active" : ""}`}
                    >
                      <span>{p.label}</span>
                      {isActive && (
                        <span
                          className="w-1.5 h-1.5 rounded-full shrink-0"
                          style={{ background: "var(--ui-success)" }}
                          title="Provider Aktif"
                        />
                      )}
                    </button>
                  );
                })}
                <button
                  type="button"
                  onClick={() => {
                    setAddingCustom(true);
                    setCustomName("");
                    setCustomKind("openai_compat");
                    setEditBaseUrl("https://");
                    setEditModel("");
                    setEditFastModel("");
                    setApiKeyInput("");
                    setNotice(null);
                  }}
                  className={`orion-chip ${
                    addingCustom ? "orion-chip-custom-active" : "orion-chip-dashed"
                  }`}
                >
                  + Custom Provider
                </button>
              </div>

              {addingCustom && (
                <section
                  className="orion-card flex flex-col gap-3 p-4"
                  style={{ borderColor: "var(--ui-success-border)" }}
                >
                  <div
                    className="text-xs font-semibold"
                    style={{ color: "var(--ui-success-text)" }}
                  >
                    Tambah Custom AI Provider (Bebas)
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">Nama Provider</span>
                      <input
                        value={customName}
                        onChange={(e) => setCustomName(e.target.value)}
                        placeholder="contoh: Cerebras / Qwen / Proxy"
                        className="orion-input"
                      />
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">Tipe API</span>
                      <select
                        value={customKind}
                        onChange={(e) =>
                          setCustomKind(e.target.value as ProviderConfig["kind"])
                        }
                        className="orion-input"
                      >
                        <option value="openai_compat">OpenAI-Compatible</option>
                        <option value="gemini">Google Gemini</option>
                        <option value="anthropic">Anthropic Claude</option>
                        <option value="ollama">Local / Tanpa API Key</option>
                      </select>
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">Model Utama</span>
                      <input
                        value={editModel}
                        onChange={(e) => setEditModel(e.target.value)}
                        placeholder="contoh: qwen-plus"
                        className="orion-input"
                      />
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">Fast Model (Opsional)</span>
                      <input
                        value={editFastModel}
                        onChange={(e) => setEditFastModel(e.target.value)}
                        placeholder="Opsional"
                        className="orion-input"
                      />
                    </label>
                  </div>
                  <label className="flex flex-col gap-1 text-xs">
                    <span className="orion-muted">Base URL Endpoint</span>
                    <input
                      value={editBaseUrl}
                      onChange={(e) => setEditBaseUrl(e.target.value)}
                      placeholder="https://api.example.com/v1"
                      className="orion-input"
                    />
                  </label>
                  {customKind !== "ollama" && (
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">API Key (Opsional sekarang)</span>
                      <input
                        type="password"
                        value={apiKeyInput}
                        onChange={(e) => setApiKeyInput(e.target.value)}
                        placeholder="Tempel API Key…"
                        className="orion-input"
                      />
                    </label>
                  )}
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() => void handleCreateCustomProvider()}
                      className="orion-btn orion-btn-success-solid font-semibold"
                    >
                      Simpan Custom Provider
                    </button>
                    <button
                      type="button"
                      onClick={() => setAddingCustom(false)}
                      className="orion-btn"
                    >
                      Batal
                    </button>
                  </div>
                </section>
              )}

              <section className="orion-card px-4 py-3 flex items-center justify-between gap-3">
                <div>
                  <div className="text-[13px] font-medium">Dual-Model Routing (Opsional)</div>
                  <div className="orion-muted text-[11px]">
                    Pisahkan provider cepat/hemat untuk watcher proaktif dari model utama Pill.
                  </div>
                </div>
                <select
                  value={prefs?.fast_provider_id ?? ""}
                  onChange={(e) =>
                    void savePrefs({ fast_provider_id: e.target.value || null })
                  }
                  className="orion-input shrink-0"
                >
                  <option value="">Sama dengan Utama</option>
                  {providers.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.label}
                    </option>
                  ))}
                </select>
              </section>

              <section className="orion-card px-4 py-3 flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <div className="text-[13px] font-medium">
                    Pemakaian Hari Ini (Estimasi Kuota BYOK)
                  </div>
                  <button
                    type="button"
                    onClick={() => void orionIpc.getDailyUsage().then(setUsageRows)}
                    className="orion-btn orion-btn-ghost text-[11px] py-0.5 px-2"
                    style={{ color: "var(--ui-accent-text)" }}
                  >
                    Refresh
                  </button>
                </div>
                {usageRows.length === 0 ? (
                  <div className="orion-muted text-[11px]">
                    Belum ada pemakaian API tercatat hari ini.
                  </div>
                ) : (
                  <div className="flex flex-col gap-1.5">
                    {usageRows.map((row) => (
                      <div
                        key={row.provider_id}
                        className="flex items-center justify-between text-xs px-2.5 py-1.5 rounded-lg"
                        style={{
                          background: "var(--ui-input)",
                          border: "1px solid var(--ui-border)",
                        }}
                      >
                        <span className="font-semibold uppercase text-[11px]">
                          {row.provider_id}
                        </span>
                        <span className="orion-muted font-mono text-[11px]">
                          {row.request_count} req · ~{row.est_total_tokens.toLocaleString()} tok
                        </span>
                      </div>
                    ))}
                  </div>
                )}
                {prefs && (
                  <div className="border-t orion-divider pt-2.5 flex items-center justify-between gap-3 text-xs">
                    <div>
                      <div className="font-medium">Batas Budget Token Harian (0 = Tanpa Batas)</div>
                      <div className="orion-muted text-[10.5px]">
                        Otomatis hentikan panggilan cloud saat estimasi token harian tercapai.
                      </div>
                    </div>
                    <input
                      type="number"
                      min={0}
                      step={5000}
                      value={prefs.daily_token_budget ?? 0}
                      onChange={(e) =>
                        void savePrefs({
                          daily_token_budget: Math.max(0, Number(e.target.value) || 0),
                        })
                      }
                      className="orion-input w-28 font-mono text-right"
                    />
                  </div>
                )}
              </section>

              {currentProvider && (
                <section className="orion-card flex flex-col gap-3 p-4">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="text-[13px] font-semibold">{currentProvider.label}</span>
                      <span className="orion-tertiary text-[10.5px] font-mono">
                        {currentProvider.kind}
                      </span>
                    </div>
                    {prefs?.active_provider_id === currentProvider.id && (
                      <span
                        className="text-[10.5px] font-semibold px-2 py-0.5 rounded-full"
                        style={{
                          background: "var(--ui-success-soft)",
                          color: "var(--ui-success-text)",
                          border: "1px solid var(--ui-success-border)",
                        }}
                      >
                        Provider Aktif
                      </span>
                    )}
                  </div>

                  <div className="grid grid-cols-2 gap-3">
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">Model Utama</span>
                      <input
                        value={editModel}
                        onChange={(e) => setEditModel(e.target.value)}
                        className="orion-input"
                      />
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="orion-muted">Fast Watcher Model (Opsional)</span>
                      <input
                        value={editFastModel}
                        onChange={(e) => setEditFastModel(e.target.value)}
                        placeholder="Otomatis ikut model utama"
                        className="orion-input"
                      />
                    </label>
                  </div>

                  <label className="flex flex-col gap-1 text-xs">
                    <span className="orion-muted">Base URL Endpoint</span>
                    <input
                      value={editBaseUrl}
                      onChange={(e) => setEditBaseUrl(e.target.value)}
                      className="orion-input"
                    />
                  </label>

                  {currentProvider.requires_api_key && (
                    <div className="flex flex-col gap-1.5">
                      <label className="orion-muted text-xs">
                        API Key{" "}
                        {currentProvider.masked_api_key
                          ? `(Tersimpan: ${currentProvider.masked_api_key})`
                          : "(Belum diisi)"}
                      </label>
                      <div className="flex gap-2">
                        <input
                          type="password"
                          value={apiKeyInput}
                          onChange={(e) => setApiKeyInput(e.target.value)}
                          placeholder="Masukkan API Key baru…"
                          className="orion-input flex-1"
                        />
                        <button
                          type="button"
                          onClick={() => void handleSaveKey()}
                          className="orion-btn orion-btn-primary shrink-0"
                        >
                          Simpan Key
                        </button>
                        {currentProvider.has_api_key && (
                          <button
                            type="button"
                            onClick={() => void handleDeleteKey()}
                            className="orion-btn orion-btn-danger shrink-0"
                          >
                            Hapus
                          </button>
                        )}
                      </div>
                    </div>
                  )}

                  <div className="flex flex-wrap gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => void handleSaveProviderMeta()}
                      className="orion-btn"
                    >
                      Simpan Model/URL
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleSetActiveProvider()}
                      className="orion-btn orion-btn-success"
                    >
                      {prefs?.active_provider_id === currentProvider.id
                        ? "Provider Aktif ✓"
                        : "Jadikan Aktif"}
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleTest()}
                      className="orion-btn orion-btn-soft"
                    >
                      Test Connection
                    </button>
                    {currentProvider.id.startsWith("custom-") && (
                      <button
                        type="button"
                        onClick={() => void handleDeleteProvider(currentProvider.id)}
                        className="orion-btn orion-btn-danger"
                      >
                        Hapus Provider
                      </button>
                    )}
                  </div>
                </section>
              )}
            </div>
          )}

          {tab === "screen_voice" && prefs && (
            <div className="flex flex-col gap-4">
              {renderSectionHeader(
                "Screen & Voice",
                "Pengaturan Smart Debounce layar dan dukungan suara 4 bahasa (ID, EN, ZH, TL).",
              )}

              <section className="orion-card px-4 py-1.5">
                <Toggle
                  label="Smart Screen Awareness"
                  hint="Pantau layar lokal di RAM dengan pixel diff & debounce."
                  checked={prefs.screen_awareness_enabled}
                  onChange={(v) => void savePrefs({ screen_awareness_enabled: v })}
                />
                <div className="border-t orion-divider">
                  <Toggle
                    label="Voice Listening"
                    hint="Aktifkan kontrol suara multibahasa (modul cpal + STT di Pill)."
                    checked={prefs.voice_listening_enabled}
                    onChange={(v) => void savePrefs({ voice_listening_enabled: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Bacakan Jawaban Otomatis (TTS)"
                    hint="Gunakan suara bawaan OS (ID/EN/ZH/TL) untuk membaca balasan Orion secara otomatis."
                    checked={prefs.auto_speak_tts}
                    onChange={(v) => void savePrefs({ auto_speak_tts: v })}
                  />
                </div>
              </section>

              <section className="orion-card p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium">Interval Smart Debounce</span>
                  <span
                    className="font-mono font-semibold px-2 py-0.5 rounded-full"
                    style={{
                      background: "var(--ui-accent-soft)",
                      color: "var(--ui-accent-text)",
                    }}
                  >
                    {prefs.debounce_ms} ms
                  </span>
                </div>
                <input
                  type="range"
                  min={500}
                  max={3000}
                  step={100}
                  value={prefs.debounce_ms}
                  onChange={(e) => void savePrefs({ debounce_ms: Number(e.target.value) })}
                  className="orion-range"
                />
                <div className="orion-muted text-[11px]">
                  Makin besar jeda, makin hemat token API saat kamu sedang mengetik atau menggulir layar.
                </div>
              </section>

              <section className="orion-card p-4 flex flex-col gap-3">
                <div className="text-[13px] font-medium">Mode Mikrofon</div>
                <div className="flex flex-wrap gap-2">
                  {(
                    [
                      { id: "push_to_talk", label: "Push-to-Talk" },
                      { id: "wake_word", label: 'Always-On ("Hey Orion")' },
                      { id: "full_mic", label: "Full Mic On (100% Aktif)" },
                    ] as { id: VoiceMode; label: string }[]
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() =>
                        void savePrefs({
                          voice_mode: m.id,
                          voice_listening_enabled:
                            m.id === "wake_word" || m.id === "full_mic"
                              ? true
                              : prefs.voice_listening_enabled,
                        })
                      }
                      className={`orion-chip px-3.5 py-2 ${
                        prefs.voice_mode === m.id ? "orion-chip-active" : ""
                      }`}
                    >
                      {m.label}
                    </button>
                  ))}
                </div>

                <div className="text-[13px] font-medium pt-2 border-t orion-divider">
                  Bahasa Suara Prioritas
                </div>
                <div className="grid grid-cols-2 gap-2">
                  {VOICE_LANGS.map((lang) => {
                    const active = prefs.voice_languages.includes(lang.code);
                    return (
                      <button
                        key={lang.code}
                        type="button"
                        onClick={() => toggleVoiceLang(lang.code)}
                        className={`orion-chip justify-between px-3 py-2 ${
                          active ? "orion-chip-active" : ""
                        }`}
                      >
                        <span>{lang.label}</span>
                        <span>{active ? "✓" : ""}</span>
                      </button>
                    );
                  })}
                </div>
              </section>
            </div>
          )}

          {tab === "privacy" && prefs && (
            <div className="flex flex-col gap-4">
              {renderSectionHeader(
                "Privacy & Snooze",
                "Kontrol perlindungan data sensitif lokal dan jeda proaktif Orion.",
              )}

              <section className="orion-card px-4 py-1.5">
                <Toggle
                  label="Auto-Privacy Protect"
                  hint="Otomatis jeda capture pada Password Manager, Incognito, Banking/OTP, dan aplikasi chat."
                  checked={prefs.auto_privacy_protect}
                  onChange={(v) => void savePrefs({ auto_privacy_protect: v })}
                />
                <div className="border-t orion-divider">
                  <Toggle
                    label="Bagikan Info Spek Komputer ke Orion"
                    hint="Izinkan Orion tahu OS/CPU/RAM/GPU lokal untuk rekomendasi model & bantuan teknis."
                    checked={prefs.share_system_specs ?? true}
                    onChange={(v) => void savePrefs({ share_system_specs: v })}
                  />
                </div>
                <div className="border-t orion-divider">
                  <Toggle
                    label="Sensor Email Pribadi (Regex Lokal)"
                    hint="Ubah alamat email menjadi [REDACTED_EMAIL] sebelum dikirim ke cloud API."
                    checked={prefs.redact_emails}
                    onChange={(v) => void savePrefs({ redact_emails: v })}
                  />
                </div>

                <div className="border-t orion-divider py-3 flex flex-col gap-2">
                  <label className="orion-muted text-xs">
                    Daftar Aplikasi / Judul Sensitif Kustom (pisahkan koma)
                  </label>
                  <div className="flex gap-2">
                    <input
                      value={sensitiveAppsDraft}
                      onChange={(e) => setSensitiveAppsDraft(e.target.value)}
                      placeholder="contoh: Notion, Discord, Pajak"
                      className="orion-input flex-1"
                    />
                    <button
                      type="button"
                      onClick={() =>
                        void savePrefs({
                          sensitive_apps: sensitiveAppsDraft
                            .split(",")
                            .map((s) => s.trim())
                            .filter(Boolean),
                        })
                      }
                      className="orion-btn shrink-0"
                    >
                      Simpan
                    </button>
                  </div>
                </div>

                <div className="border-t orion-divider py-3 flex flex-col gap-2">
                  <div className="orion-muted text-xs">
                    Uji Redaksi PII Lokal (API key, OTP, NIK, Kartu, HP)
                  </div>
                  <div className="flex gap-2">
                    <input
                      value={piiSample}
                      onChange={(e) => setPiiSample(e.target.value)}
                      placeholder="Contoh: OTP 482910 HP +6281234567890"
                      className="orion-input flex-1"
                    />
                    <button
                      type="button"
                      onClick={() => {
                        void orionIpc
                          .previewPiiRedaction(piiSample)
                          .then((rep) =>
                            setPiiPreview(
                              `${rep.redacted_text} (${rep.total_redactions} disensor)`,
                            ),
                          );
                      }}
                      className="orion-btn orion-btn-soft shrink-0"
                    >
                      Tes Sensor
                    </button>
                  </div>
                  {piiPreview && (
                    <div
                      className="text-[11px] font-mono px-2.5 py-2 rounded-lg"
                      style={{
                        background: "var(--ui-success-soft)",
                        border: "1px solid var(--ui-success-border)",
                        color: "var(--ui-success-text)",
                      }}
                    >
                      {piiPreview}
                    </div>
                  )}
                </div>

                <div className="border-t orion-divider py-3 flex flex-col gap-2">
                  <div className="text-[13px] font-medium">Level Privasi Layar (3 Tingkat)</div>
                  <div className="grid grid-cols-3 gap-2">
                    {(
                      [
                        { id: "strict", label: "Strict (Pause)" },
                        { id: "smart_blur", label: "Smart Blur (Lokal)" },
                        { id: "off", label: "Off (Apa Adanya)" },
                      ] as { id: PrivacyLevel; label: string }[]
                    ).map((lvl) => (
                      <button
                        key={lvl.id}
                        type="button"
                        onClick={() => void savePrefs({ privacy_level: lvl.id })}
                        className={`orion-chip justify-center py-2 ${
                          (prefs.privacy_level ?? "strict") === lvl.id ? "orion-chip-active" : ""
                        }`}
                      >
                        {lvl.label}
                      </button>
                    ))}
                  </div>
                  {(prefs.privacy_level ?? "strict") === "off" && (
                    <div
                      className="px-2.5 py-1.5 rounded-lg text-[10.5px] border"
                      style={{
                        background: "var(--ui-warn-soft)",
                        borderColor: "var(--ui-warn-border)",
                        color: "var(--ui-warn-text)",
                      }}
                    >
                      Peringatan: Privasi layar OFF — seluruh layar dikirim apa adanya tanpa sensor. Aktifkan hanya saat sengaja ingin menunjukkan chat atau dokumen tertentu.
                    </div>
                  )}
                  {(prefs.privacy_level ?? "strict") === "smart_blur" && (
                    <div className="flex flex-col gap-2 pt-1">
                      <div className="orion-muted text-[11px]">
                        Smart Blur otomatis menyensor field password Windows (UI Automation) + zona blur manual berikut di RAM sebelum unggah:
                      </div>
                      <div className="flex flex-wrap gap-1.5">
                        {(
                          [
                            { id: "top-right", label: "+ Pojok Kanan Atas (Saldo)", x: 0.68, y: 0.0, w: 0.32, h: 0.25 },
                            { id: "left-sidebar", label: "+ Sidebar Kiri (Chat)", x: 0.0, y: 0.0, w: 0.24, h: 1.0 },
                            { id: "bottom-bar", label: "+ Bar Bawah (Taskbar)", x: 0.0, y: 0.88, w: 1.0, h: 0.12 },
                          ] as BlurZone[]
                        ).map((preset) => (
                          <button
                            key={preset.id}
                            type="button"
                            onClick={() => {
                              const curr = prefs.blur_zones ?? [];
                              if (curr.some((z) => z.id === preset.id)) return;
                              void savePrefs({
                                blur_zones: [...curr, { ...preset, label: preset.label.replace("+ ", "") }],
                              });
                            }}
                            className="orion-btn !py-1 !px-2 !text-[10.5px]"
                          >
                            {preset.label}
                          </button>
                        ))}
                      </div>
                      {(prefs.blur_zones ?? []).length > 0 && (
                        <div className="flex flex-wrap gap-1.5">
                          {(prefs.blur_zones ?? []).map((z) => (
                            <span
                              key={z.id}
                              className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10.5px] border"
                              style={{
                                background: "var(--ui-accent-soft)",
                                borderColor: "var(--ui-accent-border)",
                                color: "var(--ui-accent-text)",
                              }}
                            >
                              <span>{z.label}</span>
                              <button
                                type="button"
                                onClick={() =>
                                  void savePrefs({
                                    blur_zones: (prefs.blur_zones ?? []).filter((b) => b.id !== z.id),
                                  })
                                }
                                className="border-0 bg-transparent cursor-pointer font-bold"
                                style={{ color: "inherit" }}
                              >
                                ×
                              </button>
                            </span>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  <div className="flex items-center gap-2 pt-1.5">
                    <button
                      type="button"
                      disabled={loadingScreenPreview}
                      onClick={() => {
                        setLoadingScreenPreview(true);
                        void orionIpc
                          .previewScreenForAi()
                          .then((res) => setScreenPreview(res))
                          .catch((err) =>
                            setNotice({ kind: "err", text: `Gagal pratinjau layar: ${String(err)}` }),
                          )
                          .finally(() => setLoadingScreenPreview(false));
                      }}
                      className="orion-btn orion-btn-soft !py-1.5 !px-3 !text-[11px]"
                    >
                      {loadingScreenPreview
                        ? "Menangkap layar…"
                        : "Lihat yang akan dikirim ke AI"}
                    </button>
                    {screenPreview && (
                      <button
                        type="button"
                        onClick={() => setScreenPreview(null)}
                        className="orion-btn orion-btn-ghost !py-1.5 !px-2.5 !text-[11px]"
                      >
                        Tutup Pratinjau
                      </button>
                    )}
                  </div>
                  {screenPreview && (
                    <div
                      className="p-2.5 rounded-xl border flex flex-col gap-2"
                      style={{
                        background: "var(--ui-input)",
                        borderColor: screenPreview.ok
                          ? "var(--ui-border-strong)"
                          : "var(--ui-warn-border)",
                      }}
                    >
                      <div className="text-[11px] font-medium">{screenPreview.message}</div>
                      {screenPreview.ok && screenPreview.data_base64 && (
                        <img
                          src={`data:${screenPreview.mime_type ?? "image/jpeg"};base64,${screenPreview.data_base64}`}
                          alt="Pratinjau persis gambar yang akan dikirim ke AI"
                          className="w-full rounded-lg border object-contain max-h-56"
                          style={{ borderColor: "var(--ui-border)" }}
                        />
                      )}
                    </div>
                  )}
                </div>

                <div className="border-t orion-divider py-3 flex flex-col gap-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[13px] font-medium">Log Audit Aksi Orion</span>
                    <button
                      type="button"
                      onClick={() =>
                        void orionIpc.clearActionLogs().then(() => {
                          setAuditLogs([]);
                          setNotice({ kind: "ok", text: "Log audit aksi dihapus." });
                        })
                      }
                      className="orion-btn orion-btn-danger !py-0.5 !px-2 !text-[10.5px]"
                    >
                      Hapus Log
                    </button>
                  </div>
                  <div className="flex gap-2">
                    <input
                      value={auditQuery}
                      onChange={(e) => setAuditQuery(e.target.value)}
                      placeholder="Cari log aksi (mis. chrome, minimize)…"
                      className="orion-input flex-1"
                    />
                    <button
                      type="button"
                      onClick={() =>
                        void orionIpc.listActionLogs(auditQuery || undefined, 50).then(setAuditLogs)
                      }
                      className="orion-btn shrink-0"
                    >
                      Cari
                    </button>
                  </div>
                  {auditLogs.length === 0 ? (
                    <div className="orion-muted text-[11px]">Belum ada log aksi tercatat.</div>
                  ) : (
                    <div className="orion-scroll max-h-36 overflow-y-auto flex flex-col gap-1">
                      {auditLogs.slice(0, 20).map((row) => (
                        <div
                          key={row.id}
                          className="text-[10.5px] px-2.5 py-1.5 rounded-lg border flex items-center justify-between gap-2"
                          style={{ background: "var(--ui-input)", borderColor: "var(--ui-border)" }}
                        >
                          <span className="truncate">
                            <strong>{row.ok ? "✓" : "✗"}</strong> {row.action_label}
                          </span>
                          <span className="orion-tertiary truncate max-w-[42%]" title={row.output_summary}>
                            {row.output_summary}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>

                <div className="border-t orion-divider py-3">
                  <button
                    type="button"
                    onClick={() => {
                      void orionIpc.allowScreenTemporarily(5);
                      setNotice({ kind: "ok", text: "Layar diizinkan sementara selama 5 menit." });
                    }}
                    className="orion-btn"
                  >
                    Izinkan layar ini sementara (5 menit)
                  </button>
                </div>
              </section>

              <section className="orion-card p-4 flex flex-col gap-3">
                <div className="text-[13px] font-medium">Snooze / Jangan Ganggu</div>
                <div className="flex flex-wrap gap-2">
                  {[
                    { label: "5m", mins: 5 },
                    { label: "15m", mins: 15 },
                    { label: "30m", mins: 30 },
                    { label: "1 jam", mins: 60 },
                    { label: "2 jam", mins: 120 },
                  ].map((s) => (
                    <button
                      key={s.mins}
                      type="button"
                      onClick={() => {
                        void orionIpc.setSnooze(s.mins);
                        setNotice({ kind: "info", text: `Orion di-snooze selama ${s.label}.` });
                      }}
                      className="orion-chip px-3 py-1.5"
                    >
                      {s.label}
                    </button>
                  ))}
                  <button
                    type="button"
                    onClick={() => {
                      void orionIpc.clearSnooze();
                      setNotice({ kind: "ok", text: "Snooze dimatikan — Orion aktif kembali." });
                    }}
                    className="orion-btn orion-btn-success"
                  >
                    Off / Lanjutkan
                  </button>
                </div>
              </section>

              <section className="orion-card p-4 flex flex-col gap-2.5">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium">Proactive Cooldown (Anti-Clippy)</span>
                  <span
                    className="font-mono font-semibold px-2 py-0.5 rounded-full"
                    style={{
                      background: "var(--ui-accent-soft)",
                      color: "var(--ui-accent-text)",
                    }}
                  >
                    {prefs.proactive_cooldown_mins} menit
                  </span>
                </div>
                <input
                  type="range"
                  min={5}
                  max={60}
                  step={5}
                  value={prefs.proactive_cooldown_mins}
                  onChange={(e) =>
                    void savePrefs({ proactive_cooldown_mins: Number(e.target.value) })
                  }
                  className="orion-range"
                />
              </section>

              <section className="orion-card-danger p-4 flex items-center justify-between gap-3">
                <div>
                  <div className="text-[13px] font-semibold">Riwayat Chat Lokal (SQLite)</div>
                  <div className="orion-muted text-[11px] mt-0.5">
                    Hanya menyimpan teks &amp; nama file — tidak pernah menyimpan screenshot/gambar.
                  </div>
                </div>
                {confirmClearDb ? (
                  <div className="flex gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={() => {
                        void orionIpc.clearChatHistory().then(() => {
                          setConfirmClearDb(false);
                          setNotice({ kind: "ok", text: "Semua riwayat chat lokal telah dihapus." });
                        });
                      }}
                      className="orion-btn orion-btn-danger-solid font-semibold"
                    >
                      Ya, Hapus
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirmClearDb(false)}
                      className="orion-btn"
                    >
                      Batal
                    </button>
                  </div>
                ) : (
                  <button
                    type="button"
                    onClick={() => setConfirmClearDb(true)}
                    className="orion-btn orion-btn-danger shrink-0"
                  >
                    Hapus Riwayat
                  </button>
                )}
              </section>
            </div>
          )}
        </main>
      </div>
    </div>
  );
}
