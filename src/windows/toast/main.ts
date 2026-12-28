import { onProactiveOffer, orionIpc, type ProactiveOfferEvent } from "../../lib/ipc";

const titleEl = document.getElementById("toast-title") as HTMLElement | null;
const msgEl = document.getElementById("toast-msg") as HTMLElement | null;

let currentPrompt = "Tolong bantu analisis error yang sedang aku buka.";
let dismissTimer: number | undefined;

function scheduleAutoDismiss() {
  if (dismissTimer) window.clearTimeout(dismissTimer);
  // Auto-dismiss after 7 seconds per UI_UX_SPEC.md §2.4 so Orion never feels intrusive.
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
  await onProactiveOffer(showOffer);
}

void init();
