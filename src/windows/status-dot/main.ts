import {
  onPreferencesUpdated,
  onStatusChanged,
  orionIpc,
  type OrionStatus,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";

const dotBtn = document.getElementById("dot-btn") as HTMLButtonElement | null;
const dotCore = document.getElementById("dot-core") as HTMLSpanElement | null;
const menu = document.getElementById("menu") as HTMLDivElement | null;
const menuDot = document.getElementById("menu-dot") as HTMLSpanElement | null;
const menuStatus = document.getElementById("menu-status") as HTMLSpanElement | null;
const menuTelemetry = document.getElementById("menu-telemetry") as HTMLSpanElement | null;
const pillJarvis = document.getElementById("pill-jarvis") as HTMLSpanElement | null;
const pillCursor = document.getElementById("pill-cursor") as HTMLSpanElement | null;
const pillPrivacy = document.getElementById("pill-privacy") as HTMLSpanElement | null;
const btnClearSnooze = document.getElementById("btn-clear-snooze") as HTMLButtonElement | null;
const kbdShortcut = document.getElementById("kbd-shortcut") as HTMLSpanElement | null;

let jarvisActive = false;

function formatShortcutLabel(shortcut: string, hasError?: boolean | null): string {
  if (hasError) return "2×Ctrl";
  return shortcut.replace("CommandOrControl", "Ctrl");
}

let expanded = false;
let hasBeenFocusedSinceExpand = false;

const LABELS: Record<OrionStatus, string> = {
  standby: "Standby — Siap membantu",
  capturing: "Memproses layar",
  listening: "Mendengarkan suara",
  thinking: "Berpikir…",
  offline: "Offline / API Error",
  snooze: "Snoozed",
  privacy_paused: "Auto-Privacy Pause",
};

function setChip(el: HTMLSpanElement | null, on: boolean) {
  if (!el) return;
  el.textContent = on ? "ON" : "OFF";
  el.className = `state-chip ${on ? "on" : "off"}`;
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
  if (dotCore) dotCore.className = `dot-core ${status}`;
  if (menuDot) menuDot.className = `mini-dot ${status}`;
  if (menuStatus) {
    menuStatus.textContent = opts?.error ? `Error: ${opts.error}` : LABELS[status];
  }
  if (dotBtn) {
    dotBtn.title = opts?.error ? `Orion — ${opts.error}` : `Orion — ${LABELS[status]}`;
  }
  if (typeof opts?.cursorOn === "boolean") setChip(pillCursor, opts.cursorOn);
  if (typeof opts?.privacyOn === "boolean") setChip(pillPrivacy, opts.privacyOn);
  if (btnClearSnooze) {
    const isSnoozed = status === "snooze" || Boolean(opts?.snoozeUntil);
    btnClearSnooze.classList.toggle("hidden", !isSnoozed);
  }
}

function setJarvisChip(on: boolean) {
  jarvisActive = on;
  if (!pillJarvis) return;
  pillJarvis.textContent = on ? "ON" : "OFF";
  pillJarvis.className = `state-chip ${on ? "jarvis" : "off"}`;
}

async function refreshTelemetry() {
  try {
    const t = await orionIpc.getLiveTelemetry();
    setJarvisChip(t.jarvis_active);
    if (menuTelemetry) {
      menuTelemetry.textContent = `${Math.round(t.cpu_pct)}% · ${t.ram_used_gb.toFixed(1)}G`;
    }
  } catch {
    // Non-fatal
  }
}

async function setExpanded(next: boolean) {
  if (expanded === next) return;
  expanded = next;
  dotBtn?.setAttribute("aria-expanded", String(next));
  if (next) {
    hasBeenFocusedSinceExpand = false;
    await orionIpc.setStatusDotExpanded(true);
    menu?.classList.remove("hidden");
    void refreshTelemetry();
  } else {
    hasBeenFocusedSinceExpand = false;
    menu?.classList.add("hidden");
    await orionIpc.setStatusDotExpanded(false);
  }
}

dotBtn?.addEventListener("click", () => {
  void setExpanded(!expanded);
});

document.getElementById("btn-open-pill")?.addEventListener("click", () => {
  void setExpanded(false);
  void orionIpc.togglePillWindow();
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

document.getElementById("btn-toggle-jarvis")?.addEventListener("click", () => {
  void orionIpc.setJarvisMode(!jarvisActive).then((s) => {
    setJarvisChip(
      s.agent_mode === "takeover" && Boolean(s.full_access_mode) && !s.confirm_dangerous_actions,
    );
  });
});

document.getElementById("btn-emergency-stop")?.addEventListener("click", () => {
  void orionIpc.emergencyStopAll().then(() => setJarvisChip(false));
  void setExpanded(false);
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

document.getElementById("btn-allow-5m")?.addEventListener("click", () => {
  void orionIpc.allowScreenTemporarily(5);
  void setExpanded(false);
});

document.querySelectorAll<HTMLButtonElement>(".snooze-btn").forEach((btn) => {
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

document.getElementById("btn-settings")?.addEventListener("click", () => {
  void setExpanded(false);
  void orionIpc.openSettingsWindow();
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
  if (expanded && hasBeenFocusedSinceExpand) {
    void setExpanded(false);
  }
});

async function init() {
  try {
    const s = await orionIpc.getAppState();
    applyTheme(s.theme);
    if (kbdShortcut) {
      kbdShortcut.textContent = formatShortcutLabel(s.shortcut, Boolean(s.shortcut_error));
    }
    applyStatus(s.status, {
      error: s.last_error,
      cursorOn: s.ai_cursor_enabled,
      privacyOn: s.auto_privacy_protect,
      snoozeUntil: s.snooze_until_unix,
    });
    setJarvisChip(
      s.agent_mode === "takeover" && Boolean(s.full_access_mode) && !s.confirm_dangerous_actions,
    );
  } catch {
    applyStatus("offline", { error: "Backend unavailable" });
  }

  await onPreferencesUpdated((prefs) => {
    applyTheme(prefs.theme);
    setJarvisChip(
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
