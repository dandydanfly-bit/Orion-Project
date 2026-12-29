import { useEffect, useState } from "react";
import {
  orionIpc,
  type DailyUsageRow,
  type DotPosition,
  type LocalAiDiscoveryReport,
  type OrionPreferences,
  type ProviderConfig,
  type ThemeMode,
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
    <div className="flex items-center justify-between gap-4 py-2">
      <div>
        <div className="text-[13px] font-medium">{label}</div>
        {hint && (
          <div className="text-[11px] text-[var(--orion-text-secondary)] mt-0.5">{hint}</div>
        )}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={`w-10 h-6 rounded-full p-0.5 transition-colors shrink-0 ${
          checked ? "bg-[#0a84ff]" : "bg-white/20"
        }`}
      >
        <span
          className={`block w-5 h-5 rounded-full bg-white shadow transition-transform ${
            checked ? "translate-x-4" : "translate-x-0"
          }`}
        />
      </button>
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
  const [usageRows, setUsageRows] = useState<DailyUsageRow[]>([]);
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
    const [pRes, listRes, snapRes, usageRes] = await Promise.allSettled([
      orionIpc.getPreferences(),
      orionIpc.listProviderConfigs(),
      orionIpc.getAppState(),
      orionIpc.getDailyUsage(),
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
    setLoading(false);
  }

  useEffect(() => {
    void refreshAll();
    void runLocalScan();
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
      setNotice({ kind: "ok", text: `${currentProvider?.label ?? selectedId} dijadikan provider aktif.` });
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

  const navItems: { id: TabId; label: string }[] = [
    { id: "general", label: "General" },
    { id: "providers", label: "AI Providers (BYOK)" },
    { id: "screen_voice", label: "Screen & Voice" },
    { id: "privacy", label: "Privacy & Snooze" },
  ];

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
      {/* Sleek macOS-style draggable titlebar */}
      <div
        data-tauri-drag-region
        className="h-10 shrink-0 px-3.5 flex items-center justify-between border-b border-white/10"
      >
        <div data-tauri-drag-region className="flex items-center gap-2 text-xs font-medium text-white/85">
          <span className="w-2.5 h-2.5 rounded-full bg-gradient-to-br from-[#64b5ff] to-[#b388ff]" />
          Orion Settings
        </div>
        <button
          type="button"
          onClick={() => void orionIpc.closeSettingsWindow()}
          className="w-6 h-6 rounded-full flex items-center justify-center text-white/60 hover:text-white hover:bg-white/15 transition-colors text-sm leading-none"
          title="Tutup & bebaskan RAM"
          aria-label="Close settings"
        >
          ×
        </button>
      </div>

      <div className="flex-1 flex overflow-hidden">
        <aside className="w-[184px] shrink-0 border-r border-white/10 p-3 flex flex-col gap-1">
          {navItems.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                setTab(item.id);
                setNotice(null);
              }}
              className={`text-left px-3 py-2 rounded-lg text-[12.5px] transition-colors ${
                tab === item.id
                  ? "bg-[#0a84ff]/25 text-white font-medium"
                  : "text-[var(--orion-text-secondary)] hover:bg-white/8 hover:text-white"
              }`}
            >
              {item.label}
            </button>
          ))}
        </aside>

        <main className="flex-1 p-5 overflow-y-auto flex flex-col gap-4">
          {loading && !prefs && (
            <div className="text-xs text-[var(--orion-text-secondary)] py-8 text-center">
              Memuat pengaturan Orion…
            </div>
          )}

          {notice && (
            <div
              className={`text-xs px-3 py-2 rounded-lg border ${
                notice.kind === "ok"
                  ? "bg-[#30d158]/15 border-[#30d158]/35 text-[#78e896]"
                  : notice.kind === "err"
                    ? "bg-[#ff453a]/15 border-[#ff453a]/35 text-[#ff8a84]"
                    : "bg-white/8 border-white/15 text-white/80"
              }`}
            >
              {notice.text}
            </div>
          )}

          {tab === "general" && prefs && (
            <div className="flex flex-col gap-4">
              <header>
                <h2 className="text-[15px] font-semibold m-0">General</h2>
                <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                  Perilaku startup, tampilan ala macOS, shortcut, dan kursor AI Orion.
                </p>
              </header>

              <section className="rounded-xl border border-white/10 bg-white/5 px-4 py-2 divide-y divide-white/8">
                <Toggle
                  label="Auto-Start saat Login"
                  hint="Jalankan Orion diam-diam di System Tray saat laptop dinyalakan."
                  checked={prefs.auto_start}
                  onChange={(v) => void savePrefs({ auto_start: v })}
                />
                <Toggle
                  label='Animasi Welcome "hello"'
                  hint="Tampilkan sambutan ala macOS 2,8 detik saat startup lalu destroy dari RAM."
                  checked={prefs.show_hello_on_startup}
                  onChange={(v) => void savePrefs({ show_hello_on_startup: v })}
                />
                <Toggle
                  label="Double-tap Ctrl (Bebas Konflik Windows)"
                  hint="Ketuk tombol Ctrl kiri/kanan 2x cepat untuk buka/tutup Pill — tidak mengganggu Ctrl+C/V/S."
                  checked={prefs.double_ctrl_enabled}
                  onChange={(v) => void savePrefs({ double_ctrl_enabled: v })}
                />
                <Toggle
                  label="AI Companion Cursor (2 Kursor di Layar)"
                  hint="Kursor multiplayer click-through bernama Orion berdampingan dengan mouse aslimu."
                  checked={prefs.ai_cursor_enabled}
                  onChange={(v) => void savePrefs({ ai_cursor_enabled: v })}
                />
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[13px] font-medium">Warna Kursor Orion</div>
                    <div className="text-[11px] text-[var(--orion-text-secondary)]">
                      Pilih warna aksen kursor AI &amp; name tag Orion.
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    {CURSOR_COLORS.map((c) => (
                      <button
                        key={c.value}
                        type="button"
                        onClick={() => void savePrefs({ cursor_color: c.value })}
                        title={c.name}
                        className={`w-5 h-5 rounded-full transition-transform ${
                          prefs.cursor_color.toLowerCase() === c.value.toLowerCase()
                            ? "ring-2 ring-white scale-110"
                            : "opacity-75 hover:opacity-100"
                        }`}
                        style={{ background: c.value }}
                      />
                    ))}
                  </div>
                </div>
                <div className="border-t border-white/10 pt-3 flex flex-col gap-2">
                  <div className="flex items-center justify-between text-xs">
                    <div>
                      <span className="font-medium">Jumlah Kursor AI (Multi-Cursor Swarm)</span>
                      <div className="text-[11px] text-[var(--orion-text-secondary)]">
                        Default 1 kursor agar tenang; geser hingga 10 kursor AI serentak.
                      </div>
                    </div>
                    <span className="font-mono text-[#64b5ff] font-semibold">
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
                    className="w-full accent-[#0a84ff]"
                  />
                  <div className="flex flex-wrap gap-1.5">
                    {[
                      { name: "Orion", color: prefs.cursor_color },
                      { name: "Scout", color: "#9F7AEA" },
                      { name: "Docs", color: "#30D158" },
                      { name: "Review", color: "#FF9F0A" },
                      { name: "Debug", color: "#FF453A" },
                      { name: "Design", color: "#FF6482" },
                      { name: "Perf", color: "#64D2FF" },
                      { name: "Guard", color: "#FFD60A" },
                      { name: "Test", color: "#32D74B" },
                      { name: "Synth", color: "#BF5AF2" },
                    ]
                      .slice(0, Math.max(1, Math.min(10, prefs.max_ai_cursors ?? 1)))
                      .map((a) => (
                        <span
                          key={a.name}
                          className="px-2 py-0.5 rounded-full text-[10px] font-semibold text-white"
                          style={{ background: a.color }}
                        >
                          {a.name}
                        </span>
                      ))}
                  </div>
                </div>
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    onClick={() => void orionIpc.demoAiCursor()}
                    className="px-3 py-1.5 rounded-lg bg-[#0a84ff]/25 border border-[#0a84ff]/45 text-white text-xs font-medium hover:bg-[#0a84ff]/35 transition-colors"
                  >
                    Tes Gerak AI Cursor
                  </button>
                  <button
                    type="button"
                    onClick={() => void orionIpc.demoCursorSwarm(Math.max(2, prefs.max_ai_cursors ?? 10))}
                    className="px-3 py-1.5 rounded-lg bg-[#9f7aea]/25 border border-[#9f7aea]/45 text-white text-xs font-medium hover:bg-[#9f7aea]/35 transition-colors"
                  >
                    Tes Swarm ({Math.max(2, prefs.max_ai_cursors ?? 10)} Kursor)
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void orionIpc.clearExtraCursors();
                      setPrefs({ ...prefs, max_ai_cursors: 1 });
                    }}
                    className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs hover:bg-white/15 transition-colors"
                  >
                    Reset 1 Kursor
                  </button>
                  <button
                    type="button"
                    onClick={() => void orionIpc.triggerTestProactiveToast()}
                    className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs hover:bg-white/15 transition-colors"
                  >
                    Tes Proactive Toast
                  </button>
                  <button
                    type="button"
                    onClick={() => void orionIpc.openOnboardingWindow()}
                    className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs hover:bg-white/15 transition-colors"
                  >
                    Jalankan Onboarding
                  </button>
                </div>
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 p-4 grid grid-cols-2 gap-3">
                {shortcutError && (
                  <div className="col-span-2 text-xs px-3 py-2 rounded-lg bg-[#ffd60a]/12 border border-[#ffd60a]/35 text-[#ffe680] flex flex-col gap-2">
                    <span>⚠ {shortcutError}</span>
                    <div className="flex gap-2">
                      <button
                        type="button"
                        onClick={() => void savePrefs({ shortcut: "CommandOrControl+Space" })}
                        className="px-2.5 py-1 rounded-md bg-white/12 hover:bg-white/20 text-white text-[11px]"
                      >
                        Pakai Ctrl + Space
                      </button>
                      <button
                        type="button"
                        onClick={() => void savePrefs({ shortcut: "Alt+Shift+Space" })}
                        className="px-2.5 py-1 rounded-md bg-white/12 hover:bg-white/20 text-white text-[11px]"
                      >
                        Pakai Alt + Shift + Space
                      </button>
                    </div>
                  </div>
                )}
                <label className="flex flex-col gap-1 text-xs">
                  <span className="text-[var(--orion-text-secondary)]">Global Shortcut Pill</span>
                  <select
                    value={prefs.shortcut}
                    onChange={(e) => void savePrefs({ shortcut: e.target.value })}
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  >
                    {SHORTCUT_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value} className="bg-[#1c1c1e]">
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="flex flex-col gap-1 text-xs">
                  <span className="text-[var(--orion-text-secondary)]">Posisi Status Dot</span>
                  <select
                    value={prefs.dot_position}
                    onChange={(e) =>
                      void savePrefs({ dot_position: e.target.value as DotPosition })
                    }
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  >
                    <option value="top_center" className="bg-[#1c1c1e]">
                      Atas Tengah
                    </option>
                    <option value="top_left" className="bg-[#1c1c1e]">
                      Pojok Kiri Atas
                    </option>
                    <option value="top_right" className="bg-[#1c1c1e]">
                      Pojok Kanan Atas
                    </option>
                  </select>
                </label>

                <label className="flex flex-col gap-1 text-xs">
                  <span className="text-[var(--orion-text-secondary)]">Tema</span>
                  <select
                    value={prefs.theme}
                    onChange={(e) => void savePrefs({ theme: e.target.value as ThemeMode })}
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  >
                    <option value="auto" className="bg-[#1c1c1e]">
                      Auto (Ikuti OS)
                    </option>
                    <option value="dark" className="bg-[#1c1c1e]">
                      Dark
                    </option>
                    <option value="light" className="bg-[#1c1c1e]">
                      Light
                    </option>
                  </select>
                </label>
              </section>
            </div>
          )}

          {tab === "providers" && (
            <div className="flex flex-col gap-4">
              <header>
                <h2 className="text-[15px] font-semibold m-0">AI Providers (BYOK &amp; AI Lokal Otomatis)</h2>
                <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                  API Key disimpan aman di Windows Credential Manager — atau pakai AI lokal yang terdeteksi otomatis di komputermu.
                </p>
              </header>

              <section className="rounded-xl border border-[#0a84ff]/25 bg-[#0a84ff]/8 p-3.5 flex flex-col gap-2.5">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <div className="text-[12.5px] font-semibold text-white">
                      Komputer &amp; AI Lokal (Auto-Discovery)
                    </div>
                    <div className="text-[11px] text-[var(--orion-text-secondary)]">
                      {discovery
                        ? `${discovery.system.os_name} · ${discovery.system.cpu_cores} core · RAM ${discovery.system.total_ram_gb} GB (${discovery.system.available_ram_gb} GB kosong)${discovery.system.gpu_name ? ` · GPU: ${discovery.system.gpu_name}` : ""}`
                        : "Memindai spesifikasi komputer & server AI lokal…"}
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={scanningLocal}
                    onClick={() => void runLocalScan()}
                    className="px-2.5 py-1 rounded-lg bg-white/12 border border-white/15 text-[11px] shrink-0 hover:bg-white/20"
                  >
                    {scanningLocal ? "Memindai…" : "Scan Ulang"}
                  </button>
                </div>

                {discovery && (
                  <>
                    <div className="text-[11px] text-[#78e896]">
                      Rekomendasi ukuran model lokal untuk laptop ini:{" "}
                      <strong>{discovery.system.recommended_local_tier}</strong> (misal{" "}
                      <code className="text-white">{discovery.system.recommended_model}</code>)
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
                              className="flex items-center justify-between gap-2 px-2.5 py-2 rounded-lg bg-black/30 border border-white/10 text-xs"
                            >
                              <div className="min-w-0">
                                <div className="font-medium flex items-center gap-1.5">
                                  <span
                                    className={`w-2 h-2 rounded-full ${
                                      ai.running ? "bg-[#30d158]" : "bg-[#ffd60a]"
                                    }`}
                                  />
                                  <span>{ai.label}</span>
                                  <span className="text-[10px] text-[var(--orion-text-secondary)]">
                                    {ai.running ? "Running" : "Terpasang (belum nyala)"}
                                  </span>
                                </div>
                                <div className="text-[10.5px] text-[var(--orion-text-secondary)] truncate">
                                  {ai.models.length > 0
                                    ? `Model: ${ai.models.map((m) => (m.size_gb ? `${m.name} (${m.size_gb}GB)` : m.name)).join(", ")}`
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
                                className="px-2.5 py-1 rounded-md bg-[#30d158]/20 border border-[#30d158]/40 text-[#78e896] text-[10.5px] shrink-0"
                              >
                                Pakai Otak Ini
                              </button>
                            </div>
                          );
                        })}
                      {discovery.local_ais.every((a) => !a.running && !a.installed_on_disk) && (
                        <div className="text-[11px] text-[var(--orion-text-secondary)]">
                          Belum ada server AI lokal yang terdeteksi. Kamu tetap bisa mencoba{" "}
                          <strong>Demo Sandbox (Offline)</strong> atau install Ollama / LM Studio.
                        </div>
                      )}
                    </div>
                  </>
                )}
              </section>

              <div className="flex flex-wrap gap-2">
                {providers.map((p) => {
                  const isActive = prefs?.active_provider_id === p.id;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => selectProvider(p)}
                      className={`px-3 py-1.5 rounded-lg border text-xs transition-colors flex items-center gap-1.5 ${
                        selectedId === p.id
                          ? "border-[#0a84ff] bg-[#0a84ff]/20 text-white"
                          : "border-white/15 bg-white/5 text-[var(--orion-text-secondary)]"
                      }`}
                    >
                      <span>{p.label}</span>
                      {isActive && <span className="w-1.5 h-1.5 rounded-full bg-[#30d158]" />}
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
                  className={`px-3 py-1.5 rounded-lg border text-xs transition-colors ${
                    addingCustom
                      ? "border-[#30d158] bg-[#30d158]/20 text-[#86efac]"
                      : "border-dashed border-white/25 bg-white/5 text-white/80 hover:border-white/45"
                  }`}
                >
                  + Custom Provider
                </button>
              </div>

              {addingCustom && (
                <section className="flex flex-col gap-3 rounded-xl border border-[#30d158]/35 bg-white/5 p-4">
                  <div className="text-xs font-semibold text-[#86efac]">
                    Tambah Custom AI Provider (Bebas)
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">Nama Provider</span>
                      <input
                        value={customName}
                        onChange={(e) => setCustomName(e.target.value)}
                        placeholder="contoh: Cerebras / Qwen / Proxy"
                        className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                      />
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">Tipe API</span>
                      <select
                        value={customKind}
                        onChange={(e) =>
                          setCustomKind(e.target.value as ProviderConfig["kind"])
                        }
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
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">Model Utama</span>
                      <input
                        value={editModel}
                        onChange={(e) => setEditModel(e.target.value)}
                        placeholder="contoh: qwen-plus"
                        className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                      />
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">Fast Model (Opsional)</span>
                      <input
                        value={editFastModel}
                        onChange={(e) => setEditFastModel(e.target.value)}
                        placeholder="Opsional"
                        className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                      />
                    </label>
                  </div>
                  <label className="flex flex-col gap-1 text-xs">
                    <span className="text-[var(--orion-text-secondary)]">Base URL Endpoint</span>
                    <input
                      value={editBaseUrl}
                      onChange={(e) => setEditBaseUrl(e.target.value)}
                      placeholder="https://api.example.com/v1"
                      className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                    />
                  </label>
                  {customKind !== "ollama" && (
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">API Key (Opsional sekarang)</span>
                      <input
                        type="password"
                        value={apiKeyInput}
                        onChange={(e) => setApiKeyInput(e.target.value)}
                        placeholder="Tempel API Key…"
                        className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                      />
                    </label>
                  )}
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() => void handleCreateCustomProvider()}
                      className="px-3.5 py-1.5 rounded-lg bg-[#30d158] text-black text-xs font-semibold"
                    >
                      Simpan Custom Provider
                    </button>
                    <button
                      type="button"
                      onClick={() => setAddingCustom(false)}
                      className="px-3 py-1.5 rounded-lg border border-white/15 text-xs"
                    >
                      Batal
                    </button>
                  </div>
                </section>
              )}

              <section className="rounded-xl border border-white/10 bg-white/5 px-4 py-3 flex flex-col gap-2">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[13px] font-medium">Dual-Model Routing (Opsional)</div>
                    <div className="text-[11px] text-[var(--orion-text-secondary)]">
                      Pisahkan provider cepat/hemat untuk watcher proaktif dari model utama Pill.
                    </div>
                  </div>
                  <select
                    value={prefs?.fast_provider_id ?? ""}
                    onChange={(e) =>
                      void savePrefs({ fast_provider_id: e.target.value || null })
                    }
                    className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                  >
                    <option value="" className="bg-[#1c1c1e]">
                      Sama dengan Utama
                    </option>
                    {providers.map((p) => (
                      <option key={p.id} value={p.id} className="bg-[#1c1c1e]">
                        {p.label}
                      </option>
                    ))}
                  </select>
                </div>
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 px-4 py-3 flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <div className="text-[13px] font-medium">Pemakaian Hari Ini (Estimasi Kuota BYOK)</div>
                  <button
                    type="button"
                    onClick={() => void orionIpc.getDailyUsage().then(setUsageRows)}
                    className="text-[11px] text-[#64b5ff] hover:underline"
                  >
                    Refresh
                  </button>
                </div>
                {usageRows.length === 0 ? (
                  <div className="text-[11px] text-[var(--orion-text-secondary)]">
                    Belum ada pemakaian API tercatat hari ini.
                  </div>
                ) : (
                  <div className="flex flex-col gap-1.5">
                    {usageRows.map((row) => (
                      <div
                        key={row.provider_id}
                        className="flex items-center justify-between text-xs px-2.5 py-1.5 rounded-lg bg-black/25"
                      >
                        <span className="font-medium uppercase text-[11px]">{row.provider_id}</span>
                        <span className="text-[var(--orion-text-secondary)] font-mono text-[11px]">
                          {row.request_count} req · ~{row.est_total_tokens.toLocaleString()} tok
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </section>

              {currentProvider && (
                <section className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/5 p-4">
                  <div className="grid grid-cols-2 gap-3">
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">Model Utama</span>
                      <input
                        value={editModel}
                        onChange={(e) => setEditModel(e.target.value)}
                        className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                      />
                    </label>
                    <label className="flex flex-col gap-1 text-xs">
                      <span className="text-[var(--orion-text-secondary)]">
                        Fast Watcher Model (Opsional)
                      </span>
                      <input
                        value={editFastModel}
                        onChange={(e) => setEditFastModel(e.target.value)}
                        placeholder="Otomatis ikut model utama"
                        className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                      />
                    </label>
                  </div>

                  <label className="flex flex-col gap-1 text-xs">
                    <span className="text-[var(--orion-text-secondary)]">Base URL Endpoint</span>
                    <input
                      value={editBaseUrl}
                      onChange={(e) => setEditBaseUrl(e.target.value)}
                      className="px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                    />
                  </label>

                  {currentProvider.requires_api_key && (
                    <div className="flex flex-col gap-1.5">
                      <label className="text-xs text-[var(--orion-text-secondary)]">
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
                          className="flex-1 px-3 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
                        />
                        <button
                          type="button"
                          onClick={() => void handleSaveKey()}
                          className="px-3 py-1.5 rounded-lg bg-[#0a84ff] text-white text-xs font-medium"
                        >
                          Simpan Key
                        </button>
                        {currentProvider.has_api_key && (
                          <button
                            type="button"
                            onClick={() => void handleDeleteKey()}
                            className="px-2.5 py-1.5 rounded-lg border border-[#ff453a]/40 text-[#ff8a84] text-xs"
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
                      className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs hover:bg-white/15"
                    >
                      Simpan Model/URL
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleSetActiveProvider()}
                      className="px-3 py-1.5 rounded-lg border border-[#30d158]/40 bg-[#30d158]/15 text-[#78e896] text-xs"
                    >
                      {prefs?.active_provider_id === currentProvider.id
                        ? "Provider Aktif ✓"
                        : "Jadikan Aktif"}
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleTest()}
                      className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs hover:bg-white/15"
                    >
                      Test Connection
                    </button>
                    {currentProvider.id.startsWith("custom-") && (
                      <button
                        type="button"
                        onClick={() => void handleDeleteProvider(currentProvider.id)}
                        className="px-3 py-1.5 rounded-lg border border-[#ff453a]/40 text-[#ff8a84] text-xs"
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
              <header>
                <h2 className="text-[15px] font-semibold m-0">Screen &amp; Voice</h2>
                <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                  Pengaturan Smart Debounce layar dan dukungan suara 4 bahasa (ID, EN, ZH, TL).
                </p>
              </header>

              <section className="rounded-xl border border-white/10 bg-white/5 px-4 py-2 divide-y divide-white/8">
                <Toggle
                  label="Smart Screen Awareness"
                  hint="Pantau layar lokal di RAM dengan pixel diff & debounce (pipeline xcap di Tahap 4)."
                  checked={prefs.screen_awareness_enabled}
                  onChange={(v) => void savePrefs({ screen_awareness_enabled: v })}
                />
                <Toggle
                  label="Voice Listening"
                  hint="Aktifkan kontrol suara multibahasa (modul cpal + STT di Pill)."
                  checked={prefs.voice_listening_enabled}
                  onChange={(v) => void savePrefs({ voice_listening_enabled: v })}
                />
                <Toggle
                  label="Bacakan Jawaban Otomatis (TTS)"
                  hint="Gunakan suara bawaan OS (ID/EN/ZH/TL) untuk membaca balasan Orion secara otomatis."
                  checked={prefs.auto_speak_tts}
                  onChange={(v) => void savePrefs({ auto_speak_tts: v })}
                />
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 p-4 flex flex-col gap-3">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium">Interval Smart Debounce</span>
                  <span className="text-[#64b5ff] font-mono">{prefs.debounce_ms} ms</span>
                </div>
                <input
                  type="range"
                  min={500}
                  max={3000}
                  step={100}
                  value={prefs.debounce_ms}
                  onChange={(e) => void savePrefs({ debounce_ms: Number(e.target.value) })}
                  className="w-full accent-[#0a84ff]"
                />
                <div className="text-[11px] text-[var(--orion-text-secondary)]">
                  Makin besar jeda, makin hemat token API saat kamu sedang mengetik atau menggulir layar.
                </div>
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 p-4 flex flex-col gap-3">
                <div className="text-[13px] font-medium">Mode Mikrofon</div>
                <div className="flex gap-2">
                  {(
                    [
                      { id: "push_to_talk", label: "Push-to-Talk" },
                      { id: "wake_word", label: 'Always-On ("Hey Orion")' },
                    ] as { id: VoiceMode; label: string }[]
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => void savePrefs({ voice_mode: m.id })}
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

                <div className="text-[13px] font-medium pt-2">Bahasa Suara Prioritas</div>
                <div className="grid grid-cols-2 gap-2">
                  {VOICE_LANGS.map((lang) => {
                    const active = prefs.voice_languages.includes(lang.code);
                    return (
                      <button
                        key={lang.code}
                        type="button"
                        onClick={() => toggleVoiceLang(lang.code)}
                        className={`px-3 py-1.5 rounded-lg border text-xs text-left ${
                          active
                            ? "border-[#0a84ff] bg-[#0a84ff]/20 text-white"
                            : "border-white/15 bg-white/5 text-[var(--orion-text-secondary)]"
                        }`}
                      >
                        {active ? "✓ " : ""}
                        {lang.label}
                      </button>
                    );
                  })}
                </div>
              </section>
            </div>
          )}

          {tab === "privacy" && prefs && (
            <div className="flex flex-col gap-4">
              <header>
                <h2 className="text-[15px] font-semibold m-0">Privacy &amp; Snooze</h2>
                <p className="text-xs text-[var(--orion-text-secondary)] mt-1 mb-0">
                  Kontrol perlindungan data sensitif lokal dan jeda proaktif Orion.
                </p>
              </header>

              <section className="rounded-xl border border-white/10 bg-white/5 px-4 py-2 divide-y divide-white/8">
                <Toggle
                  label="Auto-Privacy Protect"
                  hint="Otomatis jeda capture pada Password Manager, Incognito, Banking/OTP, dan aplikasi chat."
                  checked={prefs.auto_privacy_protect}
                  onChange={(v) => void savePrefs({ auto_privacy_protect: v })}
                />
                <Toggle
                  label="Bagikan Info Spek Komputer ke Orion"
                  hint="Izinkan Orion tahu OS/CPU/RAM/GPU lokal untuk rekomendasi model & bantuan teknis."
                  checked={prefs.share_system_specs ?? true}
                  onChange={(v) => void savePrefs({ share_system_specs: v })}
                />
                <Toggle
                  label="Sensor Email Pribadi (Regex Lokal)"
                  hint="Ubah alamat email menjadi [REDACTED_EMAIL] sebelum dikirim ke cloud API."
                  checked={prefs.redact_emails}
                  onChange={(v) => void savePrefs({ redact_emails: v })}
                />
                <div className="py-3 flex flex-col gap-2">
                  <label className="text-xs text-[var(--orion-text-secondary)]">
                    Daftar Aplikasi / Judul Sensitif Kustom (pisahkan koma)
                  </label>
                  <div className="flex gap-2">
                    <input
                      value={sensitiveAppsDraft}
                      onChange={(e) => setSensitiveAppsDraft(e.target.value)}
                      placeholder="contoh: Notion, Discord, Pajak"
                      className="flex-1 px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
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
                      className="px-3 py-1.5 rounded-lg bg-white/12 border border-white/15 text-xs"
                    >
                      Simpan
                    </button>
                  </div>
                </div>
                <div className="py-3 flex flex-col gap-2">
                  <div className="text-xs text-[var(--orion-text-secondary)]">
                    Uji Redaksi PII Lokal (API key, OTP, NIK, Kartu, HP)
                  </div>
                  <div className="flex gap-2">
                    <input
                      value={piiSample}
                      onChange={(e) => setPiiSample(e.target.value)}
                      placeholder="Contoh: OTP 482910 HP +6281234567890"
                      className="flex-1 px-2.5 py-1.5 rounded-lg bg-black/35 border border-white/15 text-xs outline-none focus:border-[#0a84ff]"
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
                      className="px-3 py-1.5 rounded-lg bg-[#0a84ff]/25 border border-[#0a84ff]/45 text-xs"
                    >
                      Tes Sensor
                    </button>
                  </div>
                  {piiPreview && (
                    <div className="text-[11px] font-mono px-2.5 py-1.5 rounded-lg bg-black/35 text-[#86efac]">
                      {piiPreview}
                    </div>
                  )}
                </div>
                <div className="py-3">
                  <button
                    type="button"
                    onClick={() => {
                      void orionIpc.allowScreenTemporarily(5);
                      setNotice({ kind: "ok", text: "Layar diizinkan sementara selama 5 menit." });
                    }}
                    className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/10 text-xs hover:bg-white/15"
                  >
                    Izinkan layar ini sementara (5 menit)
                  </button>
                </div>
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 p-4 flex flex-col gap-3">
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
                      className="px-3 py-1.5 rounded-lg border border-white/15 bg-white/5 hover:bg-[#0a84ff]/20 text-xs"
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
                    className="px-3 py-1.5 rounded-lg border border-[#30d158]/40 bg-[#30d158]/15 text-[#78e896] text-xs"
                  >
                    Off / Lanjutkan
                  </button>
                </div>
              </section>

              <section className="rounded-xl border border-white/10 bg-white/5 p-4 flex flex-col gap-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium">Proactive Cooldown (Anti-Clippy)</span>
                  <span className="text-[#64b5ff] font-mono">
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
                  className="w-full accent-[#0a84ff]"
                />
              </section>

              <section className="rounded-xl border border-[#ff453a]/25 bg-[#ff453a]/8 p-4 flex items-center justify-between gap-3">
                <div>
                  <div className="text-[13px] font-medium">Riwayat Chat Lokal (SQLite)</div>
                  <div className="text-[11px] text-[var(--orion-text-secondary)]">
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
                      className="px-3 py-1.5 rounded-lg bg-[#ff453a] text-white text-xs font-medium"
                    >
                      Ya, Hapus
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirmClearDb(false)}
                      className="px-2.5 py-1.5 rounded-lg border border-white/15 text-xs"
                    >
                      Batal
                    </button>
                  </div>
                ) : (
                  <button
                    type="button"
                    onClick={() => setConfirmClearDb(true)}
                    className="px-3 py-1.5 rounded-lg border border-[#ff453a]/40 text-[#ff8a84] hover:bg-[#ff453a]/15 text-xs shrink-0"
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
