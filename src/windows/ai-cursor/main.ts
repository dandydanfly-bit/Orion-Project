import {
  onCursorsBatch,
  onCursorUpdate,
  onTakeoverBorder,
  orionIpc,
  type CursorAgent,
  type CursorUpdateEvent,
} from "../../lib/ipc";

const layer = document.getElementById("cursors-layer") as HTMLDivElement | null;
const takeoverBorder = document.getElementById("takeover-border") as HTMLDivElement | null;
const nodes = new Map<string, HTMLDivElement>();

function createCursorNode(agent: CursorAgent, index: number): HTMLDivElement {
  const el = document.createElement("div");
  el.className = "cursor-root hidden";
  el.dataset.id = agent.id;
  el.style.setProperty("--cursor-color", agent.color);
  el.style.setProperty("--float-delay", `${(index * 0.37).toFixed(2)}s`);

  const ripple = document.createElement("span");
  ripple.className = "cursor-ripple";

  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "cursor-arrow");
  svg.setAttribute("width", "24");
  svg.setAttribute("height", "24");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("fill", "none");

  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("d", "M5 3.2L19.4 12.1L12.7 13.4L9.2 19.8L5 3.2Z");
  path.setAttribute("fill", "var(--cursor-color)");
  path.setAttribute("stroke", "rgba(255,255,255,0.92)");
  path.setAttribute("stroke-width", "1.6");
  path.setAttribute("stroke-linejoin", "round");
  svg.appendChild(path);

  const wrap = document.createElement("div");
  wrap.className = "cursor-badge-wrap";

  const badge = document.createElement("span");
  badge.className = "cursor-badge";
  const dot = document.createElement("span");
  dot.className = "badge-dot";
  const label = document.createElement("span");
  label.className = "cursor-label";
  label.textContent = agent.label;
  badge.appendChild(dot);
  badge.appendChild(label);

  const hint = document.createElement("div");
  hint.className = "cursor-hint hidden";

  wrap.appendChild(badge);
  wrap.appendChild(hint);

  el.appendChild(ripple);
  el.appendChild(svg);
  el.appendChild(wrap);
  return el;
}

function updateNode(el: HTMLDivElement, agent: CursorAgent) {
  el.style.setProperty("--cursor-color", agent.color);
  el.style.transform = `translate3d(${Math.round(agent.x)}px, ${Math.round(agent.y)}px, 0)`;
  const flipLeft = agent.x > Math.max(320, window.innerWidth - 280);
  el.className = `cursor-root ${agent.visible ? agent.mode : "hidden"}${flipLeft ? " flip-left" : ""}`;

  const modeTag: Record<string, string> = {
    thinking: "Berpikir",
    pointing: "Aksi",
    listening: "Dengar",
    waiting_approval: "Izin",
    error: "Stop",
  };
  const label = el.querySelector(".cursor-label");
  if (label) {
    const base = agent.label || "Orion";
    const tag = modeTag[agent.mode];
    label.textContent = tag ? `${base} · ${tag}` : base;
  }

  const hint = el.querySelector(".cursor-hint");
  if (hint) {
    if (agent.visible && agent.hint && agent.hint.trim().length > 0) {
      hint.textContent = agent.hint.trim();
      hint.classList.remove("hidden");
    } else {
      hint.classList.add("hidden");
    }
  }
}

function applyBatch(agents: CursorAgent[]) {
  if (!layer) return;
  const seen = new Set<string>();
  const capped = agents.slice(0, 10);

  capped.forEach((agent, idx) => {
    seen.add(agent.id);
    let el = nodes.get(agent.id);
    if (!el) {
      el = createCursorNode(agent, idx);
      nodes.set(agent.id, el);
      layer.appendChild(el);
    }
    updateNode(el, agent);
  });

  // Remove any cursors outside the active swarm count to keep DOM minimal.
  for (const [id, el] of nodes.entries()) {
    if (!seen.has(id)) {
      el.remove();
      nodes.delete(id);
    }
  }
}

function applySingleFallback(ev: CursorUpdateEvent) {
  if (!layer) return;
  const primary: CursorAgent = {
    id: "orion",
    label: ev.label?.trim() || "Orion",
    color: ev.color || "#5b7996",
    x: ev.x,
    y: ev.y,
    mode: ev.mode,
    hint: ev.hint ?? null,
    visible: ev.visible,
  };
  let el = nodes.get("orion");
  if (!el) {
    el = createCursorNode(primary, 0);
    nodes.set("orion", el);
    layer.appendChild(el);
  }
  updateNode(el, primary);
}

async function init() {
  try {
    const initial = await orionIpc.getCursorsSnapshot();
    applyBatch(initial);
  } catch {
    try {
      const single = await orionIpc.getCursorState();
      applySingleFallback(single);
    } catch {
      // Wait for live event updates.
    }
  }

  await onCursorsBatch(applyBatch);
  await onCursorUpdate(applySingleFallback);
  await onTakeoverBorder((active) => {
    takeoverBorder?.classList.toggle("hidden", !active);
  });
  try {
    const st = await orionIpc.getAppState();
    takeoverBorder?.classList.toggle("hidden", st.agent_mode !== "takeover");
  } catch {
    // Ignore initial state read failures.
  }
}

void init();
