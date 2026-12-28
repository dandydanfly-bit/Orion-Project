import { onStatusChanged, orionIpc, type OrionStatus } from "../../lib/ipc";

const dotBtn = document.getElementById("dot-btn") as HTMLButtonElement | null;
const dotCore = document.getElementById("dot-core") as HTMLSpanElement | null;

const LABELS: Record<OrionStatus, string> = {
  standby: "Orion — Standby",
  capturing: "Orion — Capturing screen",
  listening: "Orion — Listening",
  thinking: "Orion — Thinking",
  offline: "Orion — Offline / API Error",
  snooze: "Orion — Snoozed",
  privacy_paused: "Orion — Auto-Privacy Paused",
};

function applyStatus(status: OrionStatus, error?: string | null) {
  if (!dotCore || !dotBtn) return;
  dotCore.className = `dot-core ${status}`;
  dotBtn.title = error ? `${LABELS[status]}: ${error}` : LABELS[status];
}

dotBtn?.addEventListener("click", () => {
  // Full quick menu popover will be expanded in Tahap 2.
  void orionIpc.togglePillWindow();
});

async function init() {
  try {
    const state = await orionIpc.getAppState();
    applyStatus(state.status, state.last_error);
  } catch {
    applyStatus("offline", "Backend unavailable");
  }

  await onStatusChanged((event) => {
    applyStatus(event.status, event.last_error);
  });
}

void init();
