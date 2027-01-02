import {
  onPreferencesUpdated,
  onStatusChanged,
  orionIpc,
  type LiveTelemetrySnapshot,
  type LyricsResult,
  type NowPlayingSnapshot,
  type OrionStatus,
  type VoiceMode,
  type WeatherSnapshot,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";

type NotchTab = "cockpit" | "music" | "weather";

interface LrcLine {
  timeSec: number;
  text: string;
}

const SVG_NS = "http://www.w3.org/2000/svg";

function makePlayPauseSvg(playing: boolean, size: number): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "currentColor");
  if (playing) {
    const r1 = document.createElementNS(SVG_NS, "rect");
    r1.setAttribute("x", "6");
    r1.setAttribute("y", "4");
    r1.setAttribute("width", "4");
    r1.setAttribute("height", "16");
    r1.setAttribute("rx", "1");
    const r2 = document.createElementNS(SVG_NS, "rect");
    r2.setAttribute("x", "14");
    r2.setAttribute("y", "4");
    r2.setAttribute("width", "4");
    r2.setAttribute("height", "16");
    r2.setAttribute("rx", "1");
    svg.append(r1, r2);
  } else {
    const poly = document.createElementNS(SVG_NS, "polygon");
    poly.setAttribute("points", "6 4 20 12 6 20 6 4");
    svg.appendChild(poly);
  }
  return svg;
}

function makeRaindropSvg(): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("width", "9");
  svg.setAttribute("height", "9");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "2");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  const path = document.createElementNS(SVG_NS, "path");
  path.setAttribute("d", "M12 2.69l5.66 5.66a8 8 0 1 1-11.31 0z");
  svg.appendChild(path);
  return svg;
}

// --- DOM References ---
const notchBar = document.getElementById("notch-bar") as HTMLButtonElement | null;
const deck = document.getElementById("deck") as HTMLElement | null;
const dotCore = document.getElementById("dot-core") as HTMLSpanElement | null;
const barClock = document.getElementById("bar-clock") as HTMLSpanElement | null;
const barEq = document.getElementById("bar-eq") as HTMLSpanElement | null;
const barTicker = document.getElementById("bar-ticker") as HTMLSpanElement | null;
const barWeather = document.getElementById("bar-weather") as HTMLSpanElement | null;

const deckClock = document.getElementById("deck-clock") as HTMLSpanElement | null;
const deckDate = document.getElementById("deck-date") as HTMLDivElement | null;
const menuDot = document.getElementById("menu-dot") as HTMLSpanElement | null;
const menuStatus = document.getElementById("menu-status") as HTMLSpanElement | null;
const hdrWxTemp = document.getElementById("hdr-wx-temp") as HTMLSpanElement | null;
const hdrWxMeta = document.getElementById("hdr-wx-meta") as HTMLSpanElement | null;
const tabMusicDot = document.getElementById("tab-music-dot") as HTMLSpanElement | null;

const valCpu = document.getElementById("val-cpu") as HTMLSpanElement | null;
const barCpu = document.getElementById("bar-cpu") as HTMLDivElement | null;
const subCpu = document.getElementById("sub-cpu") as HTMLDivElement | null;
const valRamPct = document.getElementById("val-ram-pct") as HTMLSpanElement | null;
const barRam = document.getElementById("bar-ram") as HTMLDivElement | null;
const subRam = document.getElementById("sub-ram") as HTMLDivElement | null;
const valGpu = document.getElementById("val-gpu") as HTMLDivElement | null;
const valProvider = document.getElementById("val-provider") as HTMLSpanElement | null;
const subTools = document.getElementById("sub-tools") as HTMLDivElement | null;
const valDisk = document.getElementById("val-disk") as HTMLDivElement | null;
const subDisk = document.getElementById("sub-disk") as HTMLDivElement | null;
const valBatt = document.getElementById("val-batt") as HTMLSpanElement | null;
const valBattText = document.getElementById("val-batt-text") as HTMLSpanElement | null;

const miniSrc = document.getElementById("mini-src") as HTMLSpanElement | null;
const miniTitle = document.getElementById("mini-title") as HTMLDivElement | null;
const miniArtist = document.getElementById("mini-artist") as HTMLDivElement | null;
const miniPlayBtn = document.getElementById("mini-play-btn") as HTMLButtonElement | null;

const btnToggleOmega = document.getElementById("btn-toggle-omega") as HTMLButtonElement | null;
const pillOmega = document.getElementById("pill-omega") as HTMLSpanElement | null;
const pillPrivacy = document.getElementById("pill-privacy") as HTMLSpanElement | null;
const pillVoice = document.getElementById("pill-voice") as HTMLSpanElement | null;
const pillCursor = document.getElementById("pill-cursor") as HTMLSpanElement | null;
const kbdShortcut = document.getElementById("kbd-shortcut") as HTMLSpanElement | null;
const btnClearSnooze = document.getElementById("btn-clear-snooze") as HTMLButtonElement | null;

const musSource = document.getElementById("mus-source") as HTMLSpanElement | null;
const musState = document.getElementById("mus-state") as HTMLSpanElement | null;
const musTitle = document.getElementById("mus-title") as HTMLDivElement | null;
const musArtist = document.getElementById("mus-artist") as HTMLDivElement | null;
const musPos = document.getElementById("mus-pos") as HTMLSpanElement | null;
const musDur = document.getElementById("mus-dur") as HTMLSpanElement | null;
const musBar = document.getElementById("mus-bar") as HTMLDivElement | null;
const musPlayBtn = document.getElementById("mus-play-btn") as HTMLButtonElement | null;
const lyricsCaption = document.getElementById("lyrics-caption") as HTMLSpanElement | null;
const lyricsModeBadge = document.getElementById("lyrics-mode-badge") as HTMLSpanElement | null;
const lyricsViewport = document.getElementById("lyrics-viewport") as HTMLDivElement | null;
const lyricsSearchForm = document.getElementById("lyrics-search-form") as HTMLFormElement | null;
const lyricsQueryInput = document.getElementById("lyrics-query") as HTMLInputElement | null;

const wxCity = document.getElementById("wx-city") as HTMLDivElement | null;
const wxCond = document.getElementById("wx-cond") as HTMLDivElement | null;
const wxBigTemp = document.getElementById("wx-big-temp") as HTMLDivElement | null;
const wxFeels = document.getElementById("wx-feels") as HTMLSpanElement | null;
const wxHum = document.getElementById("wx-hum") as HTMLSpanElement | null;
const wxWind = document.getElementById("wx-wind") as HTMLSpanElement | null;
const wxDays = document.getElementById("wx-days") as HTMLDivElement | null;
const cityForm = document.getElementById("city-form") as HTMLFormElement | null;
const cityInput = document.getElementById("city-input") as HTMLInputElement | null;
const opsToast = document.getElementById("ops-toast") as HTMLDivElement | null;

// --- Live State ---
let expanded = false;
let hasBeenFocusedSinceExpand = false;
let activeTab: NotchTab = "cockpit";
let omegaActive = false;
let voiceMode: VoiceMode = "push_to_talk";
let voiceEnabled = false;
let lastTelemetry: LiveTelemetrySnapshot | null = null;
let lastMedia: NowPlayingSnapshot | null = null;
let livePositionSecs = 0;
let lastTrackKey = "";
let parsedLrc: LrcLine[] = [];
let activeLrcIndex = -1;
let manualLyricsActive = false;
let savedCity: string | null = localStorage.getItem("orion_notch_city") || null;

const DAYS_ID = ["Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu"];
const MONTHS_ID = [
  "Januari",
  "Februari",
  "Maret",
  "April",
  "Mei",
  "Juni",
  "Juli",
  "Agustus",
  "September",
  "Oktober",
  "November",
  "Desember",
];

const STATUS_LABELS: Record<OrionStatus, string> = {
  standby: "Standby",
  capturing: "Aktif",
  listening: "Mendengarkan",
  thinking: "Memproses",
  offline: "Offline",
  snooze: "Snoozed",
  privacy_paused: "Privasi",
};

function pad2(n: number): string {
  return String(Math.floor(Math.max(0, n))).padStart(2, "0");
}

function formatMmSs(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${pad2(m)}:${pad2(rem)}`;
}

function formatShortcutLabel(shortcut: string, hasError?: boolean | null): string {
  if (hasError) return "2×Ctrl";
  return shortcut.replace("CommandOrControl", "Ctrl");
}

function updateClockAndTicker() {
  const now = new Date();
  const timeStr = `${pad2(now.getHours())}:${pad2(now.getMinutes())}:${pad2(now.getSeconds())}`;
  if (barClock) barClock.textContent = timeStr;
  if (deckClock) deckClock.textContent = timeStr;
  if (deckDate) {
    deckDate.textContent = `${DAYS_ID[now.getDay()]}, ${now.getDate()} ${MONTHS_ID[now.getMonth()]} ${now.getFullYear()}`;
  }

  if (lastMedia?.has_session && lastMedia.playing && !manualLyricsActive) {
    if (lastMedia.duration_secs <= 0 || livePositionSecs < lastMedia.duration_secs) {
      livePositionSecs += 1;
    }
    updateMediaProgressUi();
    syncActiveLyricLine();
  }
}

function updateCollapsedTicker() {
  if (!barTicker || !barEq) return;
  if (lastMedia?.has_session && lastMedia.playing && lastMedia.title) {
    barEq.classList.remove("hidden");
    const label = lastMedia.artist ? `${lastMedia.title} — ${lastMedia.artist}` : lastMedia.title;
    barTicker.textContent = label;
    return;
  }
  barEq.classList.add("hidden");
  if (lastTelemetry) {
    barTicker.textContent = `CPU ${Math.round(lastTelemetry.cpu_pct)}% · RAM ${lastTelemetry.ram_used_gb.toFixed(1)}G`;
  } else {
    barTicker.textContent = "Orion";
  }
}

function setChip(el: HTMLSpanElement | null, on: boolean, onLabel = "On", offLabel = "Off") {
  if (!el) return;
  el.textContent = on ? onLabel : offLabel;
  if (el === pillCursor) {
    el.className = `mini-chip ${on ? "on" : "off"}`;
  } else {
    el.className = `ctrl-chip ${on ? "on" : ""}`;
  }
}

function renderVoiceChip() {
  if (!pillVoice) return;
  if (voiceEnabled && voiceMode === "full_mic") {
    pillVoice.textContent = "Full Mic";
    pillVoice.className = "ctrl-chip on";
  } else if (voiceEnabled && voiceMode === "wake_word") {
    pillVoice.textContent = "Wake";
    pillVoice.className = "ctrl-chip on";
  } else {
    pillVoice.textContent = "PTT";
    pillVoice.className = "ctrl-chip";
  }
}

function setOmegaUi(on: boolean) {
  omegaActive = on;
  notchBar?.classList.toggle("autonomous-active", on);
  btnToggleOmega?.classList.toggle("omega-on", on);
  if (pillOmega) {
    pillOmega.textContent = on ? "On" : "Off";
    pillOmega.className = `ctrl-chip ${on ? "brass" : ""}`;
  }
}

let currentStatus: OrionStatus = "standby";

function applyStatus(
  status: OrionStatus,
  opts?: {
    error?: string | null;
    cursorOn?: boolean;
    privacyOn?: boolean;
    snoozeUntil?: number | null;
  },
) {
  currentStatus = status;
  if (dotCore) dotCore.className = `dot-core ${status}`;
  if (menuDot) menuDot.className = `mini-dot ${status}`;
  if (menuStatus) {
    menuStatus.textContent = opts?.error ? "Error" : STATUS_LABELS[status];
  }
  if (notchBar) {
    notchBar.title = opts?.error
      ? `Orion — ${opts.error}`
      : `Orion — ${STATUS_LABELS[status]}`;
  }
  if (typeof opts?.cursorOn === "boolean") setChip(pillCursor, opts.cursorOn);
  if (typeof opts?.privacyOn === "boolean") setChip(pillPrivacy, opts.privacyOn);
  if (btnClearSnooze) {
    const isSnoozed = status === "snooze" || Boolean(opts?.snoozeUntil);
    btnClearSnooze.classList.toggle("hidden", !isSnoozed);
  }
}

function renderTelemetry(t: LiveTelemetrySnapshot) {
  lastTelemetry = t;
  setOmegaUi(t.omega_active);
  voiceMode = t.voice_mode;
  voiceEnabled = t.voice_listening_enabled;
  renderVoiceChip();
  setChip(pillPrivacy, t.auto_privacy_protect);

  const cpuVal = Math.min(100, Math.max(0, t.cpu_pct));
  if (valCpu) valCpu.textContent = `${cpuVal.toFixed(1)}%`;
  if (barCpu) {
    barCpu.style.width = `${cpuVal}%`;
    barCpu.className = `meter-fill ${cpuVal >= 85 ? "hot" : cpuVal >= 65 ? "warn" : ""}`;
  }
  if (subCpu) {
    const shortBrand = t.cpu_brand
      .replace(/\(R\)|\(TM\)|CPU|Processor/gi, "")
      .replace(/\s+/g, " ")
      .trim();
    subCpu.textContent = `${t.cpu_cores} Core · ${shortBrand}`;
    subCpu.title = t.cpu_brand;
  }

  const ramPct = Math.min(100, Math.max(0, t.ram_used_pct));
  if (valRamPct) valRamPct.textContent = `${Math.round(ramPct)}%`;
  if (barRam) {
    barRam.style.width = `${ramPct}%`;
    barRam.className = `meter-fill ${ramPct >= 85 ? "hot" : ramPct >= 70 ? "warn" : "good"}`;
  }
  if (subRam) {
    subRam.textContent = `${t.ram_used_gb.toFixed(1)}/${t.ram_total_gb.toFixed(1)} GB · Sisa ${t.ram_free_gb.toFixed(1)} GB`;
    subRam.title = `Terpakai: ${t.ram_used_gb.toFixed(1)} GB | Tersisa: ${t.ram_free_gb.toFixed(1)} GB | Total: ${t.ram_total_gb.toFixed(1)} GB`;
  }

  if (valGpu) {
    valGpu.textContent = t.gpu_name || "Integrated GPU";
    valGpu.title = t.gpu_name || "Integrated GPU";
  }
  if (valProvider) {
    valProvider.textContent = t.active_provider_id;
    valProvider.title = `${t.active_provider_label} (${t.active_model})`;
  }
  if (subTools) {
    subTools.textContent = `${t.tool_count} tool · ${t.memory_count} memori · ${t.failover_ready_count} failover`;
  }

  if (valDisk) {
    valDisk.textContent = `Sisa ${t.disk_free_gb.toFixed(0)} / ${t.disk_total_gb.toFixed(0)} GB`;
  }
  if (subDisk) {
    const usedDisk = Math.max(0, t.disk_total_gb - t.disk_free_gb);
    subDisk.textContent = `Terpakai ${usedDisk.toFixed(0)} GB`;
  }
  if (valBatt && valBattText) {
    if (typeof t.battery_pct === "number") {
      valBatt.classList.toggle("charging", t.battery_charging);
      valBattText.textContent = t.battery_charging ? `${t.battery_pct}% AC` : `${t.battery_pct}%`;
    } else {
      valBatt.classList.remove("charging");
      valBattText.textContent = "AC";
    }
  }

  updateCollapsedTicker();
}

// --- Media & Synced Lyrics ---
function parseLrc(raw: string): LrcLine[] {
  const out: LrcLine[] = [];
  const re = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\](.*)/;
  for (const line of raw.split(/\r?\n/)) {
    const m = re.exec(line.trim());
    if (!m) continue;
    const min = Number(m[1]);
    const sec = Number(m[2]);
    const frac = m[3] ? Number(m[3].padEnd(3, "0")) / 1000 : 0;
    const text = m[4].trim();
    if (text) {
      out.push({ timeSec: min * 60 + sec + frac, text });
    }
  }
  return out.sort((a, b) => a.timeSec - b.timeSec);
}

function renderLyrics(res: LyricsResult, isManual = false) {
  if (!lyricsViewport || !lyricsCaption || !lyricsModeBadge) return;
  lyricsViewport.innerHTML = "";
  parsedLrc = [];
  activeLrcIndex = -1;

  if (!res.found || (!res.synced_lyrics && !res.plain_lyrics)) {
    lyricsCaption.textContent = res.track_name
      ? `Tidak ditemukan: ${res.track_name}`
      : "Lirik · LRCLIB";
    lyricsModeBadge.textContent = "Kosong";
    const empty = document.createElement("div");
    empty.className = "lyrics-empty";
    empty.textContent = res.track_name
      ? `Belum ada lirik di LRCLIB untuk "${res.track_name}". Coba ketik "Artis - Judul" di kolom pencarian.`
      : "Putar musik di Spotify atau browser untuk menampilkan lirik tersinkronisasi secara otomatis.";
    lyricsViewport.appendChild(empty);
    return;
  }

  const headerLabel = res.artist_name ? `${res.track_name} — ${res.artist_name}` : res.track_name;
  lyricsCaption.textContent = headerLabel;

  if (res.synced_lyrics && !isManual) {
    parsedLrc = parseLrc(res.synced_lyrics);
    if (parsedLrc.length > 0) {
      lyricsModeBadge.textContent = "Synced";
      parsedLrc.forEach((item, idx) => {
        const div = document.createElement("div");
        div.className = "lyric-line";
        div.dataset.idx = String(idx);
        div.textContent = item.text;
        lyricsViewport.appendChild(div);
      });
      syncActiveLyricLine(true);
      return;
    }
  }

  lyricsModeBadge.textContent = "Teks";
  const plainText =
    res.plain_lyrics || res.synced_lyrics?.replace(/\[\d{1,2}:\d{2}(?:\.\d{1,3})?\]/g, "") || "";
  for (const line of plainText.split(/\r?\n/)) {
    const div = document.createElement("div");
    div.className = "lyric-line plain";
    div.textContent = line.trim() || "\u00A0";
    lyricsViewport.appendChild(div);
  }
}

function syncActiveLyricLine(forceScroll = false) {
  if (!lyricsViewport || parsedLrc.length === 0) return;
  let nextIdx = 0;
  for (let i = 0; i < parsedLrc.length; i++) {
    if (parsedLrc[i].timeSec <= livePositionSecs + 0.6) {
      nextIdx = i;
    } else {
      break;
    }
  }
  if (!forceScroll && nextIdx === activeLrcIndex) return;
  const prevEl = lyricsViewport.querySelector<HTMLDivElement>(
    `.lyric-line[data-idx="${activeLrcIndex}"]`,
  );
  prevEl?.classList.remove("active");
  activeLrcIndex = nextIdx;
  const curEl = lyricsViewport.querySelector<HTMLDivElement>(`.lyric-line[data-idx="${nextIdx}"]`);
  if (curEl) {
    curEl.classList.add("active");
    if (expanded && activeTab === "music") {
      curEl.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }
}

function updateMediaProgressUi() {
  if (!lastMedia) return;
  const dur = Math.max(0, lastMedia.duration_secs);
  const pos = dur > 0 ? Math.min(dur, livePositionSecs) : livePositionSecs;
  if (musPos) musPos.textContent = formatMmSs(pos);
  if (musDur) musDur.textContent = formatMmSs(dur);
  if (musBar) {
    const pct = dur > 0 ? Math.min(100, (pos / dur) * 100) : 0;
    musBar.style.width = `${pct}%`;
  }
}

async function fetchLyricsForTrack(artist: string, title: string, isManual = false) {
  if (!lyricsViewport || !lyricsCaption) return;
  manualLyricsActive = isManual;
  lyricsCaption.textContent = `Mencari lirik "${title}"…`;
  if (lyricsModeBadge) lyricsModeBadge.textContent = "…";
  try {
    const res = await orionIpc.getSongLyrics(artist || null, title || null);
    renderLyrics(res, isManual);
  } catch {
    renderLyrics(
      {
        found: false,
        track_name: title,
        artist_name: artist,
        source: "LRCLIB",
      },
      isManual,
    );
  }
}

function renderMedia(snap: NowPlayingSnapshot) {
  lastMedia = snap;
  livePositionSecs = snap.position_secs;

  const isSpotify = snap.source.toLowerCase().includes("spotify");
  const isPlaying = snap.has_session && snap.playing;
  tabMusicDot?.classList.toggle("hidden", !isPlaying);

  if (miniSrc) {
    miniSrc.textContent = snap.has_session ? snap.source || "Media" : "Media";
    miniSrc.className = `src-badge ${isSpotify ? "spotify" : ""}`;
  }
  if (miniTitle) {
    miniTitle.textContent = snap.has_session && snap.title ? snap.title : "Tidak ada media diputar";
  }
  if (miniArtist) {
    miniArtist.textContent =
      snap.has_session && (snap.artist || snap.album)
        ? [snap.artist, snap.album].filter(Boolean).join(" · ")
        : "Putar Spotify atau browser untuk lirik live";
  }
  if (miniPlayBtn) {
    miniPlayBtn.replaceChildren(makePlayPauseSvg(isPlaying, 12));
  }
  if (musPlayBtn) {
    musPlayBtn.replaceChildren(makePlayPauseSvg(isPlaying, 13));
  }

  if (musSource) {
    musSource.textContent = snap.has_session ? snap.source || "System Media" : "Spotify / OS";
    musSource.className = `src-badge ${isSpotify ? "spotify" : ""}`;
  }
  if (musState) {
    musState.textContent = !snap.has_session ? "Idle" : snap.playing ? "Playing" : "Paused";
    musState.className = `mus-state ${isPlaying ? "playing" : ""}`;
  }
  if (musTitle) {
    musTitle.textContent = snap.has_session && snap.title ? snap.title : "Belum ada lagu diputar";
  }
  if (musArtist) {
    musArtist.textContent =
      snap.has_session && (snap.artist || snap.album)
        ? [snap.artist, snap.album].filter(Boolean).join(" · ")
        : "Buka Spotify, YouTube Music, atau cari lirik di bawah";
  }

  updateMediaProgressUi();
  updateCollapsedTicker();

  const trackKey = snap.has_session && snap.title ? `${snap.artist}|${snap.title}` : "";
  if (trackKey && trackKey !== lastTrackKey) {
    lastTrackKey = trackKey;
    manualLyricsActive = false;
    void fetchLyricsForTrack(snap.artist, snap.title, false);
  } else if (trackKey && !manualLyricsActive) {
    syncActiveLyricLine();
  }
}

// --- Weather ---
function formatForecastDay(isoDate: string, idx: number): string {
  if (idx === 0) return "Hari ini";
  const d = new Date(`${isoDate}T00:00:00`);
  if (Number.isNaN(d.getTime())) return isoDate;
  return `${DAYS_ID[d.getDay()].slice(0, 3)}, ${d.getDate()}`;
}

function renderWeather(w: WeatherSnapshot) {
  const tempRound = `${Math.round(w.temp_c)}°C`;
  if (barWeather) barWeather.textContent = `${Math.round(w.temp_c)}°`;
  if (hdrWxTemp) hdrWxTemp.textContent = tempRound;
  if (hdrWxMeta) hdrWxMeta.textContent = `${w.condition} · ${w.city}`;

  if (wxCity) wxCity.textContent = w.country ? `${w.city}, ${w.country}` : w.city;
  if (wxCond) wxCond.textContent = w.condition;
  if (wxBigTemp) wxBigTemp.textContent = tempRound;
  if (wxFeels) wxFeels.textContent = `Terasa ${Math.round(w.feels_like_c)}°C`;
  if (wxHum) wxHum.textContent = `Lembap ${w.humidity}%`;
  if (wxWind) wxWind.textContent = `Angin ${w.wind_kmh.toFixed(1)} km/j`;

  if (wxDays) {
    wxDays.innerHTML = "";
    w.days.slice(0, 4).forEach((day, idx) => {
      const card = document.createElement("div");
      card.className = "wx-day";

      const name = document.createElement("div");
      name.className = "wx-day-name";
      name.textContent = formatForecastDay(day.date, idx);

      const cond = document.createElement("div");
      cond.className = "wx-day-cond";
      cond.textContent = day.condition;
      cond.title = day.condition;

      const temps = document.createElement("div");
      temps.className = "wx-day-temps";
      temps.textContent = `${Math.round(day.temp_min_c)}°–${Math.round(day.temp_max_c)}°`;

      const rain = document.createElement("div");
      rain.className = "wx-day-rain";
      rain.appendChild(makeRaindropSvg());
      const pct = document.createElement("span");
      pct.textContent = `${day.rain_prob_pct}%`;
      rain.appendChild(pct);

      card.append(name, cond, temps, rain);
      wxDays.appendChild(card);
    });
  }
}

// --- Data Refresh Helpers (Native WinRT/Win32 — < 2ms, zero subprocesses) ---
let telemetryBusy = false;
async function refreshTelemetry() {
  if (telemetryBusy) return;
  telemetryBusy = true;
  try {
    const t = await orionIpc.getLiveTelemetry();
    renderTelemetry(t);
  } catch {
    // Non-fatal
  } finally {
    telemetryBusy = false;
  }
}

let mediaBusy = false;
async function refreshMedia() {
  if (mediaBusy) return;
  mediaBusy = true;
  try {
    const m = await orionIpc.getNowPlaying();
    renderMedia(m);
  } catch {
    // Non-fatal
  } finally {
    mediaBusy = false;
  }
}

async function refreshWeather(cityOverride?: string | null) {
  const target = cityOverride !== undefined ? cityOverride : savedCity;
  try {
    const w = await orionIpc.getWeatherWidget(target);
    renderWeather(w);
  } catch (err) {
    if (hdrWxMeta) hdrWxMeta.textContent = "Cuaca offline";
    if (wxCond) wxCond.textContent = String(err);
  }
}

function showOpsToast(text: string, isErr = false) {
  if (!opsToast) return;
  opsToast.textContent = text;
  opsToast.className = `ops-toast ${isErr ? "err" : ""}`;
  opsToast.classList.remove("hidden");
  window.setTimeout(() => {
    opsToast.classList.add("hidden");
  }, 4500);
}

// --- Navigation & Expand/Collapse ---
function switchTab(next: NotchTab) {
  activeTab = next;
  document.querySelectorAll<HTMLButtonElement>(".tab-btn").forEach((b) => {
    const on = b.dataset.tab === next;
    b.classList.toggle("active", on);
    b.setAttribute("aria-selected", String(on));
  });
  document.getElementById("panel-cockpit")?.classList.toggle("hidden", next !== "cockpit");
  document.getElementById("panel-music")?.classList.toggle("hidden", next !== "music");
  document.getElementById("panel-weather")?.classList.toggle("hidden", next !== "weather");

  if (next === "music") {
    void refreshMedia();
    syncActiveLyricLine(true);
  } else if (next === "weather") {
    void refreshWeather();
  }
}

async function setExpanded(next: boolean) {
  if (expanded === next) return;
  expanded = next;
  notchBar?.setAttribute("aria-expanded", String(next));
  if (next) {
    hasBeenFocusedSinceExpand = false;
    notchBar?.classList.add("hidden");
    await orionIpc.setStatusDotExpanded(true);
    deck?.classList.remove("hidden");
    if (document.hasFocus()) {
      hasBeenFocusedSinceExpand = true;
    }
    void refreshTelemetry();
    void refreshMedia();
  } else {
    hasBeenFocusedSinceExpand = false;
    deck?.classList.add("hidden");
    notchBar?.classList.remove("hidden");
    await orionIpc.setStatusDotExpanded(false);
  }
}

// --- Event Wiring ---
notchBar?.addEventListener("click", () => {
  void setExpanded(true);
});

document.getElementById("btn-collapse")?.addEventListener("click", () => {
  void setExpanded(false);
});

document.getElementById("btn-header-weather")?.addEventListener("click", () => {
  switchTab("weather");
});

document.getElementById("btn-jump-lyrics")?.addEventListener("click", () => {
  switchTab("music");
});

document.querySelectorAll<HTMLButtonElement>(".tab-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const t = btn.dataset.tab as NotchTab | undefined;
    if (t) switchTab(t);
  });
});

document.getElementById("btn-open-pill")?.addEventListener("click", () => {
  void setExpanded(false);
  void orionIpc.togglePillWindow();
});

btnToggleOmega?.addEventListener("click", () => {
  void orionIpc.setOmegaMode(!omegaActive).then((s) => {
    setOmegaUi(
      s.agent_mode === "takeover" && Boolean(s.full_access_mode) && !s.confirm_dangerous_actions,
    );
  });
});

document.getElementById("btn-toggle-privacy")?.addEventListener("click", () => {
  void orionIpc.toggleAutoPrivacy().then((s) =>
    applyStatus(s.status, {
      error: s.last_error,
      cursorOn: s.ai_cursor_enabled,
      privacyOn: s.auto_privacy_protect,
      snoozeUntil: s.snooze_until_unix,
    }),
  );
});

document.getElementById("btn-toggle-voice")?.addEventListener("click", () => {
  const switchToFull = !(voiceEnabled && voiceMode === "full_mic");
  const nextMode: VoiceMode = switchToFull ? "full_mic" : "push_to_talk";
  const nextEnabled = switchToFull;
  void orionIpc.setVoiceModeQuick(nextMode, nextEnabled).then(() => {
    voiceMode = nextMode;
    voiceEnabled = nextEnabled;
    renderVoiceChip();
  });
});

document.getElementById("btn-settings")?.addEventListener("click", () => {
  void setExpanded(false);
  void orionIpc.openSettingsWindow();
});

document.getElementById("btn-emergency-stop")?.addEventListener("click", () => {
  void orionIpc.emergencyStopAll().then(() => setOmegaUi(false));
  void setExpanded(false);
});

document.querySelectorAll<HTMLButtonElement>(".snooze-btn[data-mins]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const mins = Number(btn.dataset.mins || "15");
    void orionIpc.setSnooze(mins);
    void setExpanded(false);
  });
});

btnClearSnooze?.addEventListener("click", () => {
  void orionIpc.clearSnooze();
  void setExpanded(false);
});

document.querySelectorAll<HTMLButtonElement>("[data-media]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const cmd = btn.dataset.media;
    if (!cmd) return;
    void orionIpc.triggerMediaControl(cmd).then(() => {
      window.setTimeout(() => void refreshMedia(), 300);
    });
  });
});

document.getElementById("btn-refresh-lyrics")?.addEventListener("click", () => {
  manualLyricsActive = false;
  lastTrackKey = "";
  void refreshMedia().then(() => {
    if (lastMedia?.has_session && lastMedia.title) {
      void fetchLyricsForTrack(lastMedia.artist, lastMedia.title, false);
    }
  });
});

lyricsSearchForm?.addEventListener("submit", (e) => {
  e.preventDefault();
  const raw = lyricsQueryInput?.value.trim() || "";
  if (!raw) return;
  const parts = raw.split(/\s*-\s*/, 2);
  const artist = parts.length === 2 ? parts[0].trim() : "";
  const title = parts.length === 2 ? parts[1].trim() : raw;
  void fetchLyricsForTrack(artist, title, true);
});

cityForm?.addEventListener("submit", (e) => {
  e.preventDefault();
  const city = cityInput?.value.trim() || "";
  if (!city) return;
  savedCity = city;
  localStorage.setItem("orion_notch_city", city);
  void refreshWeather(city);
});

document.getElementById("btn-city-auto")?.addEventListener("click", () => {
  savedCity = null;
  localStorage.removeItem("orion_notch_city");
  if (cityInput) cityInput.value = "";
  void refreshWeather(null);
});

document.querySelectorAll<HTMLButtonElement>(".ops-btn[data-op]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const op = btn.dataset.op;
    if (!op) return;
    showOpsToast("Menjalankan…");
    void orionIpc
      .runQuickSystemOp(op)
      .then((msg) => showOpsToast(msg))
      .catch((err) => showOpsToast(String(err), true));
  });
});

document.getElementById("btn-allow-5m")?.addEventListener("click", () => {
  void orionIpc.allowScreenTemporarily(5).then(() => {
    showOpsToast("Layar diizinkan sementara selama 5 menit.");
  });
});

document.getElementById("btn-toggle-cursor")?.addEventListener("click", () => {
  void orionIpc.toggleAiCursor().then((s) =>
    applyStatus(s.status, {
      error: s.last_error,
      cursorOn: s.ai_cursor_enabled,
      privacyOn: s.auto_privacy_protect,
      snoozeUntil: s.snooze_until_unix,
    }),
  );
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && expanded) {
    void setExpanded(false);
  }
});

window.addEventListener("focus", () => {
  if (expanded) {
    hasBeenFocusedSinceExpand = true;
  }
});

window.addEventListener("blur", () => {
  if (!expanded || !hasBeenFocusedSinceExpand) return;
  window.setTimeout(() => {
    if (expanded && !document.hasFocus()) {
      void setExpanded(false);
    }
  }, 140);
});

async function syncInitialAppState(retries = 5): Promise<boolean> {
  for (let attempt = 0; attempt < retries; attempt++) {
    try {
      const [s, prefs] = await Promise.all([orionIpc.getAppState(), orionIpc.getPreferences()]);
      applyTheme(s.theme);
      voiceMode = prefs.voice_mode;
      voiceEnabled = prefs.voice_listening_enabled;
      renderVoiceChip();
      if (kbdShortcut) {
        kbdShortcut.textContent = formatShortcutLabel(s.shortcut, Boolean(s.shortcut_error));
      }
      applyStatus(s.status, {
        error: s.last_error,
        cursorOn: s.ai_cursor_enabled,
        privacyOn: s.auto_privacy_protect,
        snoozeUntil: s.snooze_until_unix,
      });
      setOmegaUi(
        s.agent_mode === "takeover" && Boolean(s.full_access_mode) && !s.confirm_dangerous_actions,
      );
      return true;
    } catch {
      await new Promise((r) => window.setTimeout(r, 180));
    }
  }
  return false;
}

// --- Initialization & Lightweight Native Polling ---
async function init() {
  updateClockAndTicker();
  window.setInterval(updateClockAndTicker, 1000);

  const ok = await syncInitialAppState(6);
  if (!ok) {
    applyStatus("offline", { error: "Backend unavailable" });
  }

  void refreshTelemetry();
  void refreshMedia();
  void refreshWeather();

  let tickCount = 0;
  window.setInterval(() => {
    tickCount += 1;
    if (currentStatus === "offline") {
      void syncInitialAppState(1);
    }
    if (expanded || tickCount % 2 === 0) {
      void refreshTelemetry();
    }
    if (expanded || tickCount % 2 === 0) {
      void refreshMedia();
    }
  }, 2000);

  window.setInterval(() => {
    void refreshWeather();
  }, 300_000);

  await onPreferencesUpdated((prefs) => {
    applyTheme(prefs.theme);
    voiceMode = prefs.voice_mode;
    voiceEnabled = prefs.voice_listening_enabled;
    renderVoiceChip();
    setOmegaUi(
      prefs.agent_mode === "takeover" &&
        Boolean(prefs.full_access_mode) &&
        !prefs.confirm_dangerous_actions,
    );
    void orionIpc
      .getAppState()
      .then((s) => {
        if (kbdShortcut) {
          kbdShortcut.textContent = formatShortcutLabel(s.shortcut, Boolean(s.shortcut_error));
        }
      })
      .catch(() => {});
  });

  await onStatusChanged((event) => {
    applyStatus(event.status, {
      error: event.last_error,
      cursorOn: event.ai_cursor_enabled,
      privacyOn: event.auto_privacy_protect,
      snoozeUntil: event.snooze_until_unix,
    });
  });
}

void init();
