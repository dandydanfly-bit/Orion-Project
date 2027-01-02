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
import { SparklineChart } from "./sparkline";
import { isNightHour, makeMiniWeatherIcon, renderLivingWeatherScene } from "./weatherScene";

type NotchTab = "overview" | "media" | "weather";

interface LrcLine {
  timeMs: number;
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

// --- DOM References ---
const notchBar = document.getElementById("notch-bar") as HTMLButtonElement | null;
const deck = document.getElementById("deck") as HTMLElement | null;
const dotCore = document.getElementById("dot-core") as HTMLSpanElement | null;
const barClock = document.getElementById("bar-clock") as HTMLSpanElement | null;
const barArt = document.getElementById("bar-art") as HTMLImageElement | null;
const barEq = document.getElementById("bar-eq") as HTMLSpanElement | null;
const barTicker = document.getElementById("bar-ticker") as HTMLSpanElement | null;
const barWxIcon = document.getElementById("bar-wx-icon") as HTMLSpanElement | null;
const barWeather = document.getElementById("bar-weather") as HTMLSpanElement | null;

const deckHm = document.getElementById("deck-hm") as HTMLSpanElement | null;
const deckSec = document.getElementById("deck-sec") as HTMLSpanElement | null;
const deckDate = document.getElementById("deck-date") as HTMLDivElement | null;
const menuDot = document.getElementById("menu-dot") as HTMLSpanElement | null;
const menuStatus = document.getElementById("menu-status") as HTMLSpanElement | null;
const btnSnoozeToggle = document.getElementById("btn-snooze-toggle") as HTMLButtonElement | null;
const snoozeDrawer = document.getElementById("snooze-drawer") as HTMLDivElement | null;
const btnClearSnooze = document.getElementById("btn-clear-snooze") as HTMLButtonElement | null;

const tabSlider = document.getElementById("tab-slider") as HTMLSpanElement | null;
const tabMusicDot = document.getElementById("tab-music-dot") as HTMLSpanElement | null;

// Overview Telemetry & Charts
const valCpu = document.getElementById("val-cpu") as HTMLDivElement | null;
const cpuMeta = document.getElementById("cpu-meta") as HTMLSpanElement | null;
const valGpuPct = document.getElementById("val-gpu-pct") as HTMLDivElement | null;
const gpuMeta = document.getElementById("gpu-meta") as HTMLSpanElement | null;
const valTemp = document.getElementById("val-temp") as HTMLDivElement | null;
const tempMeta = document.getElementById("temp-meta") as HTMLSpanElement | null;
const chartCpuHost = document.getElementById("chart-cpu") as HTMLDivElement | null;
const chartGpuHost = document.getElementById("chart-gpu") as HTMLDivElement | null;
const chartTempHost = document.getElementById("chart-temp") as HTMLDivElement | null;

const valRamDetail = document.getElementById("val-ram-detail") as HTMLSpanElement | null;
const valRamFree = document.getElementById("val-ram-free") as HTMLSpanElement | null;
const barRam = document.getElementById("bar-ram") as HTMLDivElement | null;
const valVram = document.getElementById("val-vram") as HTMLSpanElement | null;
const valDisk = document.getElementById("val-disk") as HTMLSpanElement | null;
const valBatt = document.getElementById("val-batt") as HTMLSpanElement | null;

const miniArtImg = document.getElementById("mini-art-img") as HTMLImageElement | null;
const miniArtPh = document.getElementById("mini-art-ph") as SVGSVGElement | null;
const miniTitle = document.getElementById("mini-title") as HTMLDivElement | null;
const miniSub = document.getElementById("mini-sub") as HTMLDivElement | null;
const miniPlayBtn = document.getElementById("mini-play-btn") as HTMLButtonElement | null;

const btnToggleOmega = document.getElementById("btn-toggle-omega") as HTMLButtonElement | null;
const btnTogglePrivacy = document.getElementById("btn-toggle-privacy") as HTMLButtonElement | null;
const btnToggleVoice = document.getElementById("btn-toggle-voice") as HTMLButtonElement | null;
const lblVoice = document.getElementById("lbl-voice") as HTMLSpanElement | null;
const kbdShortcut = document.getElementById("kbd-shortcut") as HTMLSpanElement | null;

// Media & Lyrics
const musArtImg = document.getElementById("mus-art-img") as HTMLImageElement | null;
const musArtPh = document.getElementById("mus-art-ph") as SVGSVGElement | null;
const musTitle = document.getElementById("mus-title") as HTMLDivElement | null;
const musSub = document.getElementById("mus-sub") as HTMLDivElement | null;
const musPos = document.getElementById("mus-pos") as HTMLSpanElement | null;
const musDur = document.getElementById("mus-dur") as HTMLSpanElement | null;
const musBar = document.getElementById("mus-bar") as HTMLDivElement | null;
const musPlayBtn = document.getElementById("mus-play-btn") as HTMLButtonElement | null;
const lyricsCaption = document.getElementById("lyrics-caption") as HTMLSpanElement | null;
const lyricsModeBadge = document.getElementById("lyrics-mode-badge") as HTMLSpanElement | null;
const lyricsViewport = document.getElementById("lyrics-viewport") as HTMLDivElement | null;
const lyricsSearchForm = document.getElementById("lyrics-search-form") as HTMLFormElement | null;
const lyricsQueryInput = document.getElementById("lyrics-query") as HTMLInputElement | null;

// Weather & Utilities
const wxSceneHost = document.getElementById("wx-scene-host") as HTMLDivElement | null;
const wxCity = document.getElementById("wx-city") as HTMLSpanElement | null;
const wxCond = document.getElementById("wx-cond") as HTMLSpanElement | null;
const wxBigTemp = document.getElementById("wx-big-temp") as HTMLDivElement | null;
const wxFeels = document.getElementById("wx-feels") as HTMLSpanElement | null;
const wxHum = document.getElementById("wx-hum") as HTMLSpanElement | null;
const wxWind = document.getElementById("wx-wind") as HTMLSpanElement | null;
const wxDays = document.getElementById("wx-days") as HTMLDivElement | null;
const cityForm = document.getElementById("city-form") as HTMLFormElement | null;
const cityInput = document.getElementById("city-input") as HTMLInputElement | null;
const btnToggleCursor = document.getElementById("btn-toggle-cursor") as HTMLButtonElement | null;
const opsToast = document.getElementById("ops-toast") as HTMLDivElement | null;

// --- Live Sparkline Charts ---
let cpuHovering = false;
let gpuHovering = false;
let tempHovering = false;

const cpuChart = chartCpuHost
  ? new SparklineChart({
      host: chartCpuHost,
      stroke: "#e4e2dc",
      min: 0,
      max: 100,
      unit: "%",
      onHover: (v) => {
        cpuHovering = v !== null;
        if (valCpu) {
          valCpu.textContent =
            v !== null
              ? `${v.toFixed(1)}%`
              : lastTelemetry
                ? `${lastTelemetry.cpu_pct.toFixed(0)}%`
                : "--%";
        }
      },
    })
  : null;

const gpuChart = chartGpuHost
  ? new SparklineChart({
      host: chartGpuHost,
      stroke: "#6aa6a0",
      min: 0,
      max: 100,
      unit: "%",
      onHover: (v) => {
        gpuHovering = v !== null;
        if (valGpuPct) {
          valGpuPct.textContent =
            v !== null
              ? `${v.toFixed(1)}%`
              : typeof lastTelemetry?.gpu_pct === "number"
                ? `${Math.round(lastTelemetry.gpu_pct)}%`
                : "N/A";
        }
      },
    })
  : null;

const tempChart = chartTempHost
  ? new SparklineChart({
      host: chartTempHost,
      stroke: "#d4956a",
      min: 20,
      max: 100,
      unit: "°C",
      onHover: (v) => {
        tempHovering = v !== null;
        if (valTemp) {
          const liveT = resolveTempC(lastTelemetry);
          valTemp.textContent =
            v !== null ? `${Math.round(v)}°` : liveT !== null ? `${Math.round(liveT)}°` : "--°";
        }
      },
    })
  : null;

// --- State ---
let expanded = false;
let hasBeenFocusedSinceExpand = false;
let activeTab: NotchTab = "overview";
let currentStatus: OrionStatus = "standby";
let omegaActive = false;
let voiceMode: VoiceMode = "push_to_talk";
let voiceEnabled = false;
let lastTelemetry: LiveTelemetrySnapshot | null = null;
let lastMedia: NowPlayingSnapshot | null = null;
let lastWeather: WeatherSnapshot | null = null;
let livePositionMs = 0;
let lastPerfTick = performance.now();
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
  listening: "Mendengar",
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
  return `${pad2(Math.floor(s / 60))}:${pad2(s % 60)}`;
}

function formatShortcutLabel(shortcut: string, hasError?: boolean | null): string {
  if (hasError) return "2×Ctrl";
  return shortcut.replace("CommandOrControl", "Ctrl");
}

function resolveTempC(t: LiveTelemetrySnapshot | null): number | null {
  if (!t) return null;
  if (typeof t.gpu_temp_c === "number" && t.gpu_temp_c > 0) return t.gpu_temp_c;
  if (typeof t.sys_temp_c === "number" && t.sys_temp_c > 0) return t.sys_temp_c;
  return null;
}

function shortenGpuName(raw?: string | null): string {
  if (!raw) return "iGPU";
  // Prefer discrete NVIDIA/AMD model token if multiple GPUs separated by " / "
  const parts = raw.split("/").map((s) => s.trim());
  const pick =
    parts.find((p) => /nvidia|rtx|gtx|radeon rx/i.test(p)) ?? parts[0] ?? "GPU";
  return pick
    .replace(/NVIDIA\s+GeForce\s+/i, "")
    .replace(/AMD\s+Radeon\(TM\)\s+/i, "Radeon ")
    .replace(/Intel\(R\)\s+/i, "Intel ")
    .replace(/\s+Laptop\s+GPU/i, "")
    .replace(/\s+Graphics/i, "")
    .trim();
}

function updateClock() {
  const now = new Date();
  const hh = pad2(now.getHours());
  const mm = pad2(now.getMinutes());
  const ss = pad2(now.getSeconds());
  if (barClock) barClock.textContent = `${hh}:${mm}:${ss}`;
  if (deckHm) deckHm.textContent = `${hh}:${mm}`;
  if (deckSec) deckSec.textContent = `:${ss}`;
  if (deckDate) {
    deckDate.textContent = `${DAYS_ID[now.getDay()]}, ${now.getDate()} ${MONTHS_ID[now.getMonth()]} ${now.getFullYear()}`;
  }
}

// High-precision 100ms lyrics & progress interpolator so synced lyrics follow vocals seamlessly!
function tickMediaPrecision() {
  const now = performance.now();
  const dt = now - lastPerfTick;
  lastPerfTick = now;

  if (lastMedia?.has_session && lastMedia.playing) {
    const maxMs = lastMedia.duration_secs > 0 ? lastMedia.duration_secs * 1000 : Number.MAX_SAFE_INTEGER;
    livePositionMs = Math.min(maxMs, livePositionMs + dt);
    updateMediaProgressUi();
    if (!manualLyricsActive) {
      syncActiveLyricLine();
    }
  }
}

function updateCollapsedTicker() {
  if (!barTicker || !barEq || !barArt) return;
  if (lastMedia?.has_session && lastMedia.playing && lastMedia.title) {
    if (lastMedia.artwork_data_url) {
      barArt.src = lastMedia.artwork_data_url;
      barArt.classList.remove("hidden");
      barEq.classList.add("hidden");
    } else {
      barArt.classList.add("hidden");
      barEq.classList.remove("hidden");
    }
    barTicker.textContent = lastMedia.artist
      ? `${lastMedia.title} — ${lastMedia.artist}`
      : lastMedia.title;
    return;
  }
  barArt.classList.add("hidden");
  barEq.classList.add("hidden");
  if (lastTelemetry) {
    const temp = resolveTempC(lastTelemetry);
    const tail = temp !== null ? `${Math.round(temp)}°C` : `${lastTelemetry.ram_used_gb.toFixed(1)}G`;
    barTicker.textContent = `CPU ${Math.round(lastTelemetry.cpu_pct)}% · ${tail}`;
  } else {
    barTicker.textContent = "Orion";
  }
}

function renderVoiceUi() {
  const isFull = voiceEnabled && voiceMode === "full_mic";
  const isWake = voiceEnabled && voiceMode === "wake_word";
  btnToggleVoice?.classList.toggle("active-sage", isFull || isWake);
  if (lblVoice) {
    lblVoice.textContent = isFull ? "Full Mic" : isWake ? "Wake Mic" : "Mic · PTT";
  }
}

function setOmegaUi(on: boolean) {
  omegaActive = on;
  notchBar?.classList.toggle("autonomous-active", on);
  btnToggleOmega?.classList.toggle("active-amber", on);
}

function setCursorSwitchUi(on: boolean) {
  if (!btnToggleCursor) return;
  btnToggleCursor.classList.toggle("on", on);
  btnToggleCursor.setAttribute("aria-checked", String(on));
}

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
    notchBar.title = opts?.error ? `Orion — ${opts.error}` : `Orion — ${STATUS_LABELS[status]}`;
  }
  if (typeof opts?.cursorOn === "boolean") setCursorSwitchUi(opts.cursorOn);
  if (typeof opts?.privacyOn === "boolean") {
    btnTogglePrivacy?.classList.toggle("active-sage", opts.privacyOn);
  }
  const isSnoozed = status === "snooze" || Boolean(opts?.snoozeUntil);
  btnSnoozeToggle?.classList.toggle("active", isSnoozed);
  btnClearSnooze?.classList.toggle("hidden", !isSnoozed);
}

function renderTelemetry(t: LiveTelemetrySnapshot) {
  lastTelemetry = t;
  setOmegaUi(t.omega_active);
  voiceMode = t.voice_mode;
  voiceEnabled = t.voice_listening_enabled;
  renderVoiceUi();
  btnTogglePrivacy?.classList.toggle("active-sage", t.auto_privacy_protect);

  // 1) CPU live graph
  const cpuVal = Math.min(100, Math.max(0, t.cpu_pct));
  cpuChart?.push(cpuVal);
  if (!cpuHovering && valCpu) valCpu.textContent = `${Math.round(cpuVal)}%`;
  if (cpuMeta) cpuMeta.textContent = `${t.cpu_cores} core`;

  // 2) GPU live graph
  const gpuShort = shortenGpuName(t.gpu_name);
  if (gpuMeta) {
    gpuMeta.textContent = gpuShort;
    gpuMeta.title = t.gpu_name || "GPU";
  }
  if (typeof t.gpu_pct === "number") {
    const g = Math.min(100, Math.max(0, t.gpu_pct));
    gpuChart?.push(g);
    if (!gpuHovering && valGpuPct) valGpuPct.textContent = `${Math.round(g)}%`;
  } else if (!gpuHovering && valGpuPct) {
    valGpuPct.textContent = "—";
  }

  // 3) Temperature live graph
  const tempC = resolveTempC(t);
  if (tempMeta) {
    tempMeta.textContent = typeof t.gpu_temp_c === "number" ? "GPU" : "Thermal";
  }
  if (tempC !== null) {
    tempChart?.setStroke(tempC >= 78 ? "#cf6363" : "#d4956a");
    tempChart?.push(tempC);
    if (!tempHovering && valTemp) valTemp.textContent = `${Math.round(tempC)}°`;
  } else if (!tempHovering && valTemp) {
    valTemp.textContent = "—";
  }

  // 4) Unified RAM / VRAM / Disk / Battery ribbon
  const ramPct = Math.min(100, Math.max(0, t.ram_used_pct));
  if (valRamDetail) {
    valRamDetail.textContent = `${t.ram_used_gb.toFixed(1)} / ${t.ram_total_gb.toFixed(1)} GB (${Math.round(ramPct)}%)`;
  }
  if (valRamFree) {
    valRamFree.textContent = `Sisa ${t.ram_free_gb.toFixed(1)} GB`;
  }
  if (barRam) {
    barRam.style.width = `${ramPct}%`;
    barRam.className = `mem-fill ${ramPct >= 86 ? "hot" : ramPct >= 72 ? "warn" : ""}`;
  }
  if (valVram) {
    valVram.textContent =
      typeof t.vram_used_gb === "number" && typeof t.vram_total_gb === "number"
        ? `VRAM ${t.vram_used_gb.toFixed(1)}/${t.vram_total_gb.toFixed(0)}G`
        : `${t.active_provider_id}`;
  }
  if (valDisk) {
    valDisk.textContent = `Disk sisa ${t.disk_free_gb.toFixed(0)} GB`;
  }
  if (valBatt) {
    valBatt.textContent =
      typeof t.battery_pct === "number"
        ? t.battery_charging
          ? `Baterai ${t.battery_pct}% AC`
          : `Baterai ${t.battery_pct}%`
        : "Daya AC";
  }

  updateCollapsedTicker();
}

// --- Media & Precision Synced Lyrics ---
function parseLrc(raw: string): LrcLine[] {
  const out: LrcLine[] = [];
  const tagRe = /\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g;
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const times: number[] = [];
    let match: RegExpExecArray | null;
    tagRe.lastIndex = 0;
    let lastEnd = 0;
    while ((match = tagRe.exec(trimmed)) !== null) {
      const min = Number(match[1]);
      const sec = Number(match[2]);
      const ms = match[3] ? Number(match[3].padEnd(3, "0")) : 0;
      times.push((min * 60 + sec) * 1000 + ms);
      lastEnd = tagRe.lastIndex;
    }
    const text = trimmed.slice(lastEnd).trim();
    if (!text) continue;
    for (const timeMs of times) {
      out.push({ timeMs, text });
    }
  }
  return out.sort((a, b) => a.timeMs - b.timeMs);
}

function renderLyrics(res: LyricsResult, isManual = false) {
  if (!lyricsViewport || !lyricsCaption || !lyricsModeBadge) return;
  lyricsViewport.innerHTML = "";
  parsedLrc = [];
  activeLrcIndex = -1;

  if (!res.found || (!res.synced_lyrics && !res.plain_lyrics)) {
    lyricsCaption.textContent = res.track_name ? res.track_name : "Lirik Tersinkronisasi";
    lyricsModeBadge.textContent = "Tidak tersedia";
    const empty = document.createElement("div");
    empty.className = "lyrics-empty";
    empty.textContent = res.track_name
      ? `Lirik belum ditemukan untuk "${res.track_name}". Klik ikon cari di atas untuk mencoba judul lain.`
      : "Putar musik di Spotify atau browser untuk menampilkan lirik yang mengalir presisi mengikuti alunan lagu.";
    lyricsViewport.appendChild(empty);
    return;
  }

  lyricsCaption.textContent = res.artist_name
    ? `${res.track_name} — ${res.artist_name}`
    : res.track_name;

  if (res.synced_lyrics && !isManual) {
    parsedLrc = parseLrc(res.synced_lyrics);
    if (parsedLrc.length > 0) {
      lyricsModeBadge.textContent = "Synced · Presisi";
      parsedLrc.forEach((item, idx) => {
        const div = document.createElement("div");
        div.className = "lyric-line";
        div.dataset.idx = String(idx);
        div.textContent = item.text;
        div.title = formatMmSs(item.timeMs / 1000);
        lyricsViewport.appendChild(div);
      });
      syncActiveLyricLine(true);
      return;
    }
  }

  lyricsModeBadge.textContent = "Teks";
  const plainText =
    res.plain_lyrics || res.synced_lyrics?.replace(/\[\d{1,2}:\d{2}(?:[.:]\d{1,3})?\]/g, "") || "";
  for (const line of plainText.split(/\r?\n/)) {
    const div = document.createElement("div");
    div.className = "lyric-line plain";
    div.textContent = line.trim() || "\u00A0";
    lyricsViewport.appendChild(div);
  }
}

function syncActiveLyricLine(forceScroll = false) {
  if (!lyricsViewport || parsedLrc.length === 0) return;
  // Slight +220ms anticipation aligns visual highlight right on vocal onset
  const targetMs = livePositionMs + 220;
  let nextIdx = 0;
  for (let i = 0; i < parsedLrc.length; i++) {
    if (parsedLrc[i].timeMs <= targetMs) {
      nextIdx = i;
    } else {
      break;
    }
  }
  if (!forceScroll && nextIdx === activeLrcIndex) return;
  activeLrcIndex = nextIdx;

  const lines = lyricsViewport.querySelectorAll<HTMLDivElement>(".lyric-line");
  lines.forEach((el, idx) => {
    const dist = Math.abs(idx - nextIdx);
    el.classList.toggle("active", dist === 0);
    el.classList.toggle("near", dist === 1);
  });

  const curEl = lines[nextIdx];
  if (curEl && expanded && activeTab === "media") {
    curEl.scrollIntoView({ behavior: "smooth", block: "center" });
  }
}

function updateMediaProgressUi() {
  if (!lastMedia) return;
  const durSecs = Math.max(0, lastMedia.duration_secs);
  const posSecs = livePositionMs / 1000;
  if (musPos) musPos.textContent = formatMmSs(posSecs);
  if (musDur) musDur.textContent = formatMmSs(durSecs);
  if (musBar) {
    const pct = durSecs > 0 ? Math.min(100, (posSecs / durSecs) * 100) : 0;
    musBar.style.width = `${pct}%`;
  }
}

async function fetchLyricsForTrack(artist: string, title: string, isManual = false) {
  if (!lyricsViewport || !lyricsCaption) return;
  manualLyricsActive = isManual;
  lyricsCaption.textContent = `Menyelaraskan lirik "${title}"…`;
  if (lyricsModeBadge) lyricsModeBadge.textContent = "Memuat";
  try {
    const res = await orionIpc.getSongLyrics(artist || null, title || null);
    renderLyrics(res, isManual);
  } catch {
    renderLyrics(
      { found: false, track_name: title, artist_name: artist, source: "LRCLIB" },
      isManual,
    );
  }
}

function renderArtwork(url?: string | null) {
  const hasArt = Boolean(url);
  if (miniArtImg && miniArtPh) {
    if (hasArt && url) {
      miniArtImg.src = url;
      miniArtImg.classList.remove("hidden");
      miniArtPh.classList.add("hidden");
    } else {
      miniArtImg.classList.add("hidden");
      miniArtPh.classList.remove("hidden");
    }
  }
  if (musArtImg && musArtPh) {
    if (hasArt && url) {
      musArtImg.src = url;
      musArtImg.classList.remove("hidden");
      musArtPh.classList.add("hidden");
    } else {
      musArtImg.classList.add("hidden");
      musArtPh.classList.remove("hidden");
    }
  }
}

function renderMedia(snap: NowPlayingSnapshot) {
  const trackKey = snap.has_session && snap.title ? `${snap.artist}|${snap.title}` : "";
  const trackChanged = trackKey !== lastTrackKey;
  lastMedia = snap;

  // Smooth drift correction: only jump interpolated clock if track changed or drift > 1.4s
  const reportedMs = snap.position_secs * 1000;
  if (trackChanged || !snap.playing || Math.abs(reportedMs - livePositionMs) > 1400) {
    livePositionMs = reportedMs;
  }

  const isPlaying = snap.has_session && snap.playing;
  tabMusicDot?.classList.toggle("hidden", !isPlaying);
  renderArtwork(snap.has_session ? snap.artwork_data_url : null);

  const subLine = snap.has_session
    ? [snap.artist, snap.source].filter(Boolean).join(" · ") || "OS Media"
    : "Putar Spotify atau browser untuk lirik";

  if (miniTitle) {
    miniTitle.textContent = snap.has_session && snap.title ? snap.title : "Tidak ada media aktif";
  }
  if (miniSub) miniSub.textContent = subLine;

  if (musTitle) {
    musTitle.textContent = snap.has_session && snap.title ? snap.title : "Belum ada lagu diputar";
  }
  if (musSub) musSub.textContent = subLine;

  if (miniPlayBtn) miniPlayBtn.replaceChildren(makePlayPauseSvg(isPlaying, 11));
  if (musPlayBtn) musPlayBtn.replaceChildren(makePlayPauseSvg(isPlaying, 14));

  updateMediaProgressUi();
  updateCollapsedTicker();

  if (trackKey && trackChanged) {
    lastTrackKey = trackKey;
    manualLyricsActive = false;
    void fetchLyricsForTrack(snap.artist, snap.title, false);
  } else if (trackKey && !manualLyricsActive) {
    syncActiveLyricLine();
  }
}

// --- Living Weather ---
function formatForecastDay(isoDate: string, idx: number): string {
  if (idx === 0) return "Hari ini";
  const d = new Date(`${isoDate}T00:00:00`);
  if (Number.isNaN(d.getTime())) return isoDate;
  return `${DAYS_ID[d.getDay()].slice(0, 3)}, ${d.getDate()}`;
}

function renderWeather(w: WeatherSnapshot) {
  lastWeather = w;
  const night = isNightHour();
  const tempRound = `${Math.round(w.temp_c)}°`;
  if (barWeather) barWeather.textContent = tempRound;
  if (barWxIcon) barWxIcon.replaceChildren(makeMiniWeatherIcon(w.weather_code, 12, night));

  if (wxSceneHost) {
    renderLivingWeatherScene(wxSceneHost, w.weather_code, night);
  }
  if (wxCity) wxCity.textContent = w.country ? `${w.city}, ${w.country}` : w.city;
  if (wxCond) wxCond.textContent = w.condition;
  if (wxBigTemp) wxBigTemp.textContent = tempRound;
  if (wxFeels) wxFeels.textContent = `Terasa ${Math.round(w.feels_like_c)}°`;
  if (wxHum) wxHum.textContent = `Lembap ${w.humidity}%`;
  if (wxWind) wxWind.textContent = `Angin ${w.wind_kmh.toFixed(0)} km/j`;

  if (wxDays) {
    wxDays.innerHTML = "";
    w.days.slice(0, 4).forEach((day, idx) => {
      const card = document.createElement("div");
      card.className = "wx-day";

      const name = document.createElement("div");
      name.className = "wx-day-name";
      name.textContent = formatForecastDay(day.date, idx);

      const ic = document.createElement("div");
      ic.className = "wx-day-ic";
      ic.title = day.condition;
      ic.appendChild(makeMiniWeatherIcon(day.weather_code, 16, false));

      const temps = document.createElement("div");
      temps.className = "wx-day-temps";
      temps.textContent = `${Math.round(day.temp_min_c)}° · ${Math.round(day.temp_max_c)}°`;

      const rain = document.createElement("div");
      rain.className = "wx-day-rain";
      rain.textContent = `${day.rain_prob_pct}%`;

      card.append(name, ic, temps, rain);
      wxDays.appendChild(card);
    });
  }
}

// --- Data Refresh Helpers ---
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
  }, 4000);
}

// --- Smooth Spring Tab Switching ---
function switchTab(next: NotchTab) {
  activeTab = next;
  const idxMap: Record<NotchTab, number> = { overview: 0, media: 1, weather: 2 };
  if (tabSlider) {
    tabSlider.style.transform = `translateX(${idxMap[next] * 100}%)`;
  }
  document.querySelectorAll<HTMLButtonElement>(".tab-btn").forEach((b) => {
    const on = b.dataset.tab === next;
    b.classList.toggle("active", on);
    b.setAttribute("aria-selected", String(on));
  });
  document.getElementById("panel-overview")?.classList.toggle("hidden", next !== "overview");
  document.getElementById("panel-media")?.classList.toggle("hidden", next !== "media");
  document.getElementById("panel-weather")?.classList.toggle("hidden", next !== "weather");

  if (next === "media") {
    void refreshMedia();
    syncActiveLyricLine(true);
  } else if (next === "weather") {
    if (lastWeather) renderWeather(lastWeather);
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
    snoozeDrawer?.classList.add("hidden");
    deck?.classList.add("hidden");
    notchBar?.classList.remove("hidden");
    await orionIpc.setStatusDotExpanded(false);
  }
}

// --- Event Wiring ---
notchBar?.addEventListener("click", () => void setExpanded(true));
document.getElementById("btn-collapse")?.addEventListener("click", () => void setExpanded(false));

btnSnoozeToggle?.addEventListener("click", () => {
  snoozeDrawer?.classList.toggle("hidden");
});

document.getElementById("btn-jump-media")?.addEventListener("click", () => switchTab("media"));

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

btnTogglePrivacy?.addEventListener("click", () => {
  void orionIpc.toggleAutoPrivacy().then((s) =>
    applyStatus(s.status, {
      error: s.last_error,
      cursorOn: s.ai_cursor_enabled,
      privacyOn: s.auto_privacy_protect,
      snoozeUntil: s.snooze_until_unix,
    }),
  );
});

btnToggleVoice?.addEventListener("click", () => {
  const switchToFull = !(voiceEnabled && voiceMode === "full_mic");
  const nextMode: VoiceMode = switchToFull ? "full_mic" : "push_to_talk";
  void orionIpc.setVoiceModeQuick(nextMode, switchToFull).then(() => {
    voiceMode = nextMode;
    voiceEnabled = switchToFull;
    renderVoiceUi();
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

document.querySelectorAll<HTMLButtonElement>(".snz-btn[data-mins]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const mins = Number(btn.dataset.mins || "15");
    void orionIpc.setSnooze(mins);
    void setExpanded(false);
  });
});

btnClearSnooze?.addEventListener("click", () => {
  void orionIpc.clearSnooze();
  snoozeDrawer?.classList.add("hidden");
});

document.querySelectorAll<HTMLButtonElement>("[data-media]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const cmd = btn.dataset.media;
    if (!cmd) return;
    void orionIpc.triggerMediaControl(cmd).then(() => {
      window.setTimeout(() => void refreshMedia(), 260);
    });
  });
});

document.getElementById("btn-toggle-lyric-search")?.addEventListener("click", () => {
  lyricsSearchForm?.classList.toggle("hidden");
  if (!lyricsSearchForm?.classList.contains("hidden")) {
    lyricsQueryInput?.focus();
  }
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

document.getElementById("btn-edit-city")?.addEventListener("click", () => {
  cityForm?.classList.toggle("hidden");
  if (!cityForm?.classList.contains("hidden")) {
    cityInput?.focus();
  }
});

cityForm?.addEventListener("submit", (e) => {
  e.preventDefault();
  const city = cityInput?.value.trim() || "";
  if (!city) return;
  savedCity = city;
  localStorage.setItem("orion_notch_city", city);
  cityForm.classList.add("hidden");
  void refreshWeather(city);
});

document.getElementById("btn-city-auto")?.addEventListener("click", () => {
  savedCity = null;
  localStorage.removeItem("orion_notch_city");
  if (cityInput) cityInput.value = "";
  cityForm?.classList.add("hidden");
  void refreshWeather(null);
});

btnToggleCursor?.addEventListener("click", () => {
  void orionIpc.toggleAiCursor().then((s) =>
    applyStatus(s.status, {
      error: s.last_error,
      cursorOn: s.ai_cursor_enabled,
      privacyOn: s.auto_privacy_protect,
      snoozeUntil: s.snooze_until_unix,
    }),
  );
});

document.querySelectorAll<HTMLButtonElement>(".util-action[data-op]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const op = btn.dataset.op;
    if (!op) return;
    void orionIpc
      .runQuickSystemOp(op)
      .then((msg) => showOpsToast(msg))
      .catch((err) => showOpsToast(String(err), true));
  });
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && expanded) {
    void setExpanded(false);
  }
});

window.addEventListener("focus", () => {
  if (expanded) hasBeenFocusedSinceExpand = true;
});

window.addEventListener("blur", () => {
  if (!expanded || !hasBeenFocusedSinceExpand) return;
  window.setTimeout(() => {
    if (expanded && !document.hasFocus()) {
      void setExpanded(false);
    }
  }, 150);
});

async function syncInitialAppState(retries = 6): Promise<boolean> {
  for (let attempt = 0; attempt < retries; attempt++) {
    try {
      const [s, prefs] = await Promise.all([orionIpc.getAppState(), orionIpc.getPreferences()]);
      applyTheme(s.theme);
      voiceMode = prefs.voice_mode;
      voiceEnabled = prefs.voice_listening_enabled;
      renderVoiceUi();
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

// --- Initialization ---
async function init() {
  updateClock();
  window.setInterval(updateClock, 1000);
  window.setInterval(tickMediaPrecision, 100);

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
  }, 1500);

  window.setInterval(() => {
    void refreshWeather();
  }, 300_000);

  await onPreferencesUpdated((prefs) => {
    applyTheme(prefs.theme);
    voiceMode = prefs.voice_mode;
    voiceEnabled = prefs.voice_listening_enabled;
    renderVoiceUi();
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
