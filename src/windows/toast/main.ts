import {
  onPreferencesUpdated,
  onProactiveOffer,
  orionIpc,
  type ProactiveOfferEvent,
} from "../../lib/ipc";
import { applyTheme } from "../../lib/theme";

const titleEl = document.getElementById("toast-title") as HTMLElement | null;
const msgEl = document.getElementById("toast-msg") as HTMLElement | null;
const progressEl = document.getElementById("toast-progress") as HTMLElement | null;

let currentPrompt = "Tolong bantu analisis error yang sedang aku buka.";
let dismissTimer: number | undefined;

function scheduleAutoDismiss() {
  if (dismissTimer) window.clearTimeout(dismissTimer);
  if (progressEl) {
    progressEl.classList.remove("running");
    // Trigger reflow so the 7-second bar restarts cleanly on consecutive offers.
    void progressEl.offsetWidth;
    progressEl.classList.add("running");
  }
  dismissTimer = window.setTimeout(() => {
    void orionIpc.dismissProactiveToast();
  }, 7000);
}

function showOffer(offer: ProactiveOfferEvent) {
  if (titleEl) titleEl.textContent = offer.title;
  if (msgEl) msgEl.textContent = offer.message;
  currentPrompt = offer.context_prompt;
  scheduleAutoDismiss();
}

document.getElementById("btn-accept")?.addEventListener("click", () => {
  if (dismissTimer) window.clearTimeout(dismissTimer);
  void orionIpc.acceptProactiveOffer(currentPrompt);
});

document.getElementById("btn-snooze")?.addEventListener("click", () => {
  if (dismissTimer) window.clearTimeout(dismissTimer);
  void orionIpc.setSnooze(30);
});

document.getElementById("btn-close")?.addEventListener("click", () => {
  if (dismissTimer) window.clearTimeout(dismissTimer);
  void orionIpc.dismissProactiveToast();
});

async function init() {
  try {
    const snap = await orionIpc.getAppState();
    applyTheme(snap.theme);
  } catch {
    // Follow OS default when backend isn't ready yet.
  }
  await onPreferencesUpdated((prefs) => applyTheme(prefs.theme));
  await onProactiveOffer(showOffer);
}

void init();
