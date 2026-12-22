import { listen } from "@tauri-apps/api/event";
import { Drawing } from "./drawing";
import * as Tabs from "./tabs";
import * as View from "./view";

type Doc = View.Size & { id: number; name: string; view: View.View };

const element = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const stage = element("stage");
const tabBar = element("tabs");
const status = element("status");
const zoomLabel = element("zoom");

let tabs: Tabs.Tabs<Doc> = { items: [], active: null };
let nextId = 1;
let untitled = 1;
let samples = 1;

const current = () => tabs.items.find((t) => t.id === tabs.active);
const stageSize = (): View.Size => ({ width: stage.clientWidth, height: stage.clientHeight });

const drawing = new Drawing(
  element<HTMLCanvasElement>("canvas"),
  () => {
    const ratio = devicePixelRatio;
    const doc = current();
    const view = doc?.view ?? { zoom: 1, x: 0, y: 0 };
    return {
      type: "render",
      id: doc?.id ?? 0,
      width: Math.max(1, Math.round(stage.clientWidth * ratio)),
      height: Math.max(1, Math.round(stage.clientHeight * ratio)),
      scale: view.zoom * ratio,
      tx: view.x * ratio,
      ty: view.y * ratio,
    };
  },
  (objects, ms) => {
    const doc = current();
    status.textContent = doc
      ? `${doc.width} × ${doc.height} px · ${objects} objects drawn in ${ms.toFixed(0)} ms`
      : "";
  },
  (message) => (status.textContent = `Drawing stopped: ${message}`),
);

function refresh() {
  tabBar.replaceChildren(
    ...tabs.items.map((doc) => {
      const tab = document.createElement("div");
      tab.className = "tab";
      tab.setAttribute("role", "tab");
      tab.setAttribute("aria-selected", String(doc.id === tabs.active));
      const name = document.createElement("button");
      name.textContent = doc.name;
      name.onclick = () => show({ items: tabs.items, active: doc.id });
      const x = document.createElement("button");
      x.className = "close";
      x.textContent = "×";
      x.title = "Close tab (⌘W)";
      x.onclick = () => closeTab(doc.id);
      tab.append(name, x);
      return tab;
    }),
  );
  element("empty").hidden = tabs.items.length > 0;
  updateZoom();
  drawing.redraw();
}

function show(next: Tabs.Tabs<Doc>) {
  tabs = next;
  refresh();
}

function updateZoom() {
  const doc = current();
  zoomLabel.textContent = doc ? View.percent(doc.view.zoom) : "–";
}

function open(name: string, width: number, height: number, sampleObjects: number) {
  const size = { width, height };
  const doc: Doc = { id: nextId++, name, ...size, view: View.fit(size, stageSize()) };
  drawing.send({ type: "open", id: doc.id, ...size, sampleObjects });
  show(Tabs.add(tabs, doc));
}

function closeTab(id: number) {
  drawing.send({ type: "close", id });
  show(Tabs.close(tabs, id));
}

/** Changes the front drawing's view. */
function look(change: (view: View.View, doc: Doc) => View.View) {
  const doc = current();
  if (!doc) return;
  doc.view = change(doc.view, doc);
  updateZoom();
  drawing.redraw();
}

/** Zooms about the middle of the window. */
const zoomMiddle = (zoom: (current: number) => number) =>
  look((view) => View.zoomTo(view, zoom(view.zoom), stage.clientWidth / 2, stage.clientHeight / 2));

const commands: Record<string, () => void> = {
  new: () => open(`Untitled ${untitled++}`, 1920, 1080, 0),
  "open-sample": () => open(`Sample ${samples++}`, 4000, 3000, 1000),
  "close-tab": () => tabs.active !== null && closeTab(tabs.active),
  "zoom-in": () => zoomMiddle((z) => View.step(z, 1)),
  "zoom-out": () => zoomMiddle((z) => View.step(z, -1)),
  fit: () => look((_, doc) => View.fit(doc, stageSize())),
  "actual-size": () => zoomMiddle(() => 1),
  "next-tab": () => show(Tabs.turn(tabs, 1)),
  "previous-tab": () => show(Tabs.turn(tabs, -1)),
};

for (const button of document.querySelectorAll<HTMLButtonElement>("[data-command]")) {
  button.onclick = () => commands[button.dataset.command!]();
}

// Pointer position within the stage.
const local = (event: { clientX: number; clientY: number }) => {
  const box = stage.getBoundingClientRect();
  return [event.clientX - box.left, event.clientY - box.top] as const;
};

stage.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) {
      // A mouse wheel notch is far larger than a trackpad step; limit it.
      const delta = Math.max(-50, Math.min(50, event.deltaY));
      look((view) => View.zoomTo(view, view.zoom * Math.exp(-delta * 0.01), ...local(event)));
    } else {
      look((view) => View.pan(view, -event.deltaX, -event.deltaY));
    }
  },
  { passive: false },
);

// WebKit reports a trackpad pinch as gesture events.
type Pinch = Event & { scale: number; clientX: number; clientY: number };
let pinch = 1;
stage.addEventListener("gesturestart", (event) => {
  event.preventDefault();
  pinch = 1;
});
stage.addEventListener("gesturechange", (event) => {
  event.preventDefault();
  const gesture = event as Pinch;
  const factor = gesture.scale / pinch;
  pinch = gesture.scale;
  look((view) => View.zoomTo(view, view.zoom * factor, ...local(gesture)));
});

// Drag with the middle button, or with space held, to pan.
let space = false;
let dragging: number | null = null;
const setSpace = (held: boolean) => {
  space = held;
  stage.classList.toggle("panning", held);
};
addEventListener("keydown", (event) => {
  if (event.code !== "Space") return;
  event.preventDefault();
  setSpace(true);
});
addEventListener("keyup", (event) => event.code === "Space" && setSpace(false));
addEventListener("blur", () => setSpace(false));
stage.addEventListener("pointerdown", (event) => {
  if (event.button !== 1 && !(event.button === 0 && space)) return;
  event.preventDefault();
  dragging = event.pointerId;
  stage.setPointerCapture(event.pointerId);
});
stage.addEventListener("pointermove", (event) => {
  if (event.pointerId === dragging) look((view) => View.pan(view, event.movementX, event.movementY));
});
for (const type of ["pointerup", "pointercancel", "lostpointercapture"] as const) {
  stage.addEventListener(type, () => (dragging = null));
}

new ResizeObserver(() => drawing.redraw()).observe(stage);
// The pixel ratio changes when the window moves to another kind of screen.
function watchRatio() {
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener(
    "change",
    () => {
      drawing.redraw();
      watchRatio();
    },
    { once: true },
  );
}
watchRatio();

listen<string>("menu", (event) => commands[event.payload]?.()).catch(
  (error) => (status.textContent = `Menus are not connected: ${error}`),
);

commands["open-sample"]();
