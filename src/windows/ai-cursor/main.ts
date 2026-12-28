import { onCursorUpdate, orionIpc, type CursorUpdateEvent } from "../../lib/ipc";

const root = document.getElementById("cursor-root") as HTMLDivElement | null;
const labelEl = document.getElementById("cursor-label") as HTMLSpanElement | null;
const hintEl = document.getElementById("cursor-hint") as HTMLDivElement | null;

function applyCursor(ev: CursorUpdateEvent) {
  if (!root) return;

  if (ev.color) {
    document.documentElement.style.setProperty("--cursor-color", ev.color);
  }

  root.style.transform = `translate3d(${Math.round(ev.x)}px, ${Math.round(ev.y)}px, 0)`;

  const modeClass = ev.visible ? ev.mode : "hidden";
  root.className = `cursor-root ${modeClass}`;

  if (labelEl) {
    labelEl.textContent = ev.label?.trim() || "Orion";
  }

  if (hintEl) {
    if (ev.hint && ev.hint.trim().length > 0 && ev.visible) {
      hintEl.textContent = ev.hint.trim();
      hintEl.classList.remove("hidden");
    } else {
      hintEl.classList.add("hidden");
    }
  }
}

async function init() {
  try {
    const initial = await orionIpc.getCursorState();
    applyCursor(initial);
  } catch {
    // Wait for live event updates if initial fetch is not yet ready.
  }

  await onCursorUpdate(applyCursor);
}

void init();
