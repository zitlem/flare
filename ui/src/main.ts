import { listen } from "@tauri-apps/api/event";
import { Core } from "./core";
import { ask, popup } from "./dialogs";
import { button, h } from "./dom";
import { families, listFonts, loadFont } from "./fonts";
import { Layers } from "./layers";
import { properties } from "./properties";
import { drawRuler, RULER } from "./rulers";
import * as Tabs from "./tabs";
import { editText, type Editor } from "./text-editor";
import { LOCAL, showTool, toolbar, TOOLS } from "./toolbar";
import type { Command, State } from "./types";
import * as View from "./view";

type Doc = View.Size & {
  id: number;
  name: string;
  view: View.View;
  state: State | null;
  /** Layer rows and history from the last state that had them. */
  layers: State["layers"];
  history: string[];
};

const element = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const stage = element("stage");
const work = element("work");
const tabBar = element("tabs");
const status = element("status");
const tools = element("toolbar");
const canvas = element<HTMLCanvasElement>("canvas");

let tabs: Tabs.Tabs<Doc> = { items: [], active: null };
let nextId = 1;
let untitled = 1;
let samples = 1;
let tool = "select";
let pixelPreview = false;
let dark = true;
let editor: Editor | null = null;
const thumbnails = new Map<number, HTMLCanvasElement>();

const current = () => tabs.items.find((t) => t.id === tabs.active);
const stageSize = (): View.Size => ({ width: stage.clientWidth, height: stage.clientHeight });
const report = (error: unknown) => (status.textContent = String(error));

const core = new Core(canvas, {
  frame: () => {
    const ratio = devicePixelRatio;
    const doc = current();
    const view = doc?.view ?? { zoom: 1, x: 0, y: 0 };
    return {
      id: doc?.id ?? 0,
      width: Math.max(1, Math.round(stage.clientWidth * ratio)),
      height: Math.max(1, Math.round(stage.clientHeight * ratio)),
      scale: view.zoom * ratio,
      tx: view.x * ratio,
      ty: view.y * ratio,
      ratio,
      dark,
      pixelPreview,
    };
  },
  drawn: (objects, ms) => {
    const doc = current();
    if (doc) editor?.place(doc.view);
    status.textContent = doc
      ? `${Math.round(doc.width)} × ${Math.round(doc.height)} px · ${objects} objects drawn in ${ms.toFixed(0)} ms`
      : "";
    drawRuler(element<HTMLCanvasElement>("ruler-x"), false, doc?.view ?? null);
    drawRuler(element<HTMLCanvasElement>("ruler-y"), true, doc?.view ?? null);
  },
  state: (id, json) => receive(id, JSON.parse(json) as State | null),
  failed: (message) => (status.textContent = `Drawing stopped: ${message}`),
});

/** Sends an engine call for the front document, then redraws. */
function call(method: string, args: unknown[]) {
  const doc = current();
  if (!doc) return Promise.resolve();
  const done = core.call(method, [doc.id, ...args], doc.id).catch(report);
  core.redraw();
  return done;
}

const run = (command: Command) => call("command", [JSON.stringify(command)]);

const layers = new Layers(element("layers"), run, (id) => thumbnails.get(id) ?? null);

function receive(id: number, state: State | null) {
  const doc = tabs.items.find((t) => t.id === id);
  if (!doc || !state) return;
  const committed = doc.state?.revision !== state.revision;
  doc.state = state;
  doc.width = state.width;
  doc.height = state.height;
  if (state.layers) doc.layers = state.layers;
  if (state.history) doc.history = state.history;
  if (doc.id !== tabs.active) return;
  showState(doc, state.layers !== null);
  if (committed) {
    refreshThumbnails(doc);
    needFonts(doc);
  }
  if (state.editText) startTyping(doc, state.editText);
  core.redraw();
}

/** Loads any font the drawing uses, then draws it again. */
async function needFonts(doc: Doc) {
  const missing = JSON.parse(await core.call<string>("missing_fonts", [doc.id])) as string[];
  for (const family of missing) await loadFont(core, family).catch(report);
  if (missing.length) core.redraw();
}

function startTyping(doc: Doc, edit: NonNullable<State["editText"]>) {
  editor?.finish();
  loadFont(core, edit.spec.font).catch(report);
  core.call("set_editing", [doc.id, edit.id]).catch(report);
  core.redraw();
  editor = editText(stage, edit, doc.view, (text) => {
    editor = null;
    core.call("set_editing", [doc.id, 0]).catch(report);
    core.call("command", [doc.id, JSON.stringify({ cmd: "setText", id: edit.id, text })], doc.id).catch(report);
    core.redraw();
  });
}

let shownPanel = "";

function showState(doc: Doc, lists: boolean) {
  const state = doc.state;
  if (!state) return;
  if (!LOCAL.has(tool) && state.tool !== tool) setToolButton(state.tool);
  // Rebuilding the panel would take the keyboard away, so only do it when it differs.
  const key = JSON.stringify([doc.id, state.selection, state.fill, state.stroke, state.strokeWidth, state.width,
    state.height, state.background, state.grid, state.showGrid, state.snapGrid, state.snap, families.length]);
  if (key !== shownPanel && !(state.dragging && !state.selection)) {
    shownPanel = key;
    element("properties").replaceChildren(...properties(state, run, families));
  }
  if (lists) {
    layers.show(doc.layers ?? []);
    showHistory(doc);
  }
}

function showHistory(doc: Doc) {
  const at = doc.state?.historyAt ?? 0;
  const entry = (label: string, index: number) => {
    const b = button(label, "Go to this step", () => run({ cmd: "goTo", at: index }));
    if (index > at) b.className = "undone";
    if (index === at) b.setAttribute("aria-pressed", "true");
    return b;
  };
  element("history").replaceChildren(entry("Start", 0), ...doc.history.map((label, i) => entry(label, i + 1)));
}

let thumbnailTimer = 0;

/** Redraws the layers' little pictures a moment after the last change. */
function refreshThumbnails(doc: Doc) {
  clearTimeout(thumbnailTimer);
  thumbnailTimer = window.setTimeout(async () => {
    for (const row of doc.layers?.filter((r) => r.depth === 0) ?? []) {
      const bytes = await core.call<Uint8Array>("thumbnail", [doc.id, row.id, 40]).catch(() => null);
      if (!bytes || bytes.length < 4) continue;
      const width = bytes[0] | (bytes[1] << 8);
      const height = bytes[2] | (bytes[3] << 8);
      const picture = thumbnails.get(row.id) ?? h("canvas", { className: "thumb" });
      picture.width = width;
      picture.height = height;
      const pixels = new Uint8ClampedArray(bytes.slice(4).buffer as ArrayBuffer);
      picture.getContext("2d")!.putImageData(new ImageData(pixels, width, height), 0, 0);
      thumbnails.set(row.id, picture);
    }
    if (doc.id === tabs.active) layers.show(doc.layers ?? []);
  }, 250);
}

function refresh() {
  tabBar.replaceChildren(
    ...tabs.items.map((doc) => {
      const name = button(doc.name, doc.name, () => show({ items: tabs.items, active: doc.id }));
      const x = button("×", "Close tab (⌘W)", () => closeTab(doc.id));
      x.className = "close";
      return h("div", { className: "tab", role: "tab", "aria-selected": String(doc.id === tabs.active) }, name, x);
    }),
  );
  element("empty").hidden = tabs.items.length > 0;
  updateZoom();
  core.redraw();
}

function show(next: Tabs.Tabs<Doc>) {
  editor?.finish();
  tabs = next;
  refresh();
  const doc = current();
  thumbnails.clear();
  shownPanel = "";
  if (!doc) {
    for (const id of ["properties", "layers", "history"]) element(id).replaceChildren();
    return;
  }
  // The tool belongs to the window, so tell the document about it.
  run({ cmd: "setTool", tool: LOCAL.has(tool) ? "select" : tool }).then(() => refreshThumbnails(doc));
  showState(doc, true);
}

function updateZoom() {
  const doc = current();
  element("zoom").textContent = doc ? View.percent(doc.view.zoom) : "–";
}

async function open(name: string, width: number, height: number, sampleObjects: number) {
  const size = { width, height };
  const doc: Doc = {
    id: nextId++, name, ...size, view: View.fit(size, stageSize()), state: null, layers: [], history: [],
  };
  core.call("open", [doc.id, width, height, sampleObjects]).catch(report);
  show(Tabs.add(tabs, doc));
}

function closeTab(id: number) {
  core.call("close", [id]).catch(report);
  show(Tabs.close(tabs, id));
}

/** Changes the front drawing's view. */
function look(change: (view: View.View, doc: Doc) => View.View) {
  const doc = current();
  if (!doc) return;
  doc.view = change(doc.view, doc);
  updateZoom();
  core.redraw();
}

/** Zooms about the middle of the window. */
const zoomMiddle = (zoom: (current: number) => number) =>
  look((view) => View.zoomTo(view, zoom(view.zoom), stage.clientWidth / 2, stage.clientHeight / 2));

function setToolButton(id: string) {
  tool = id;
  showTool(tools, id);
  stage.dataset.tool = id;
}

function setTool(id: string) {
  editor?.finish();
  setToolButton(id);
  if (!LOCAL.has(id)) run({ cmd: "setTool", tool: id });
}

function setTheme(next: boolean) {
  dark = next;
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  core.redraw();
}

async function newDocument() {
  const answer = await ask("New drawing", [
    { key: "width", label: "Width", value: "1920" },
    { key: "height", label: "Height", value: "1080" },
  ], "Create");
  if (!answer) return;
  const size = (v: string, or: number) => Math.round(Math.min(100_000, Math.max(1, Number(v) || or)));
  open(`Untitled ${untitled++}`, size(answer.width, 1920), size(answer.height, 1080), 0);
}

async function canvasSize() {
  const doc = current();
  if (!doc) return;
  const answer = await ask("Canvas size", [
    { key: "width", label: "Width", value: String(doc.width) },
    { key: "height", label: "Height", value: String(doc.height) },
  ]);
  if (answer) run({ cmd: "setCanvas", width: Number(answer.width), height: Number(answer.height) });
}

/** Places picture files in the front drawing, making one if none is open. */
async function placeFiles(files: Iterable<File>) {
  for (const file of files) {
    if (!current()) await open(`Untitled ${untitled++}`, 1920, 1080, 0);
    const bytes = new Uint8Array(await file.arrayBuffer());
    await call("place_image", [bytes, file.name.replace(/\.[^.]+$/, "") || "Picture"]);
  }
  if (tool !== "select") setTool("select");
}

function chooseImage() {
  const input = h("input", { type: "file", accept: "image/png,image/jpeg,image/gif,image/webp", multiple: true });
  input.onchange = () => void placeFiles(input.files ?? []);
  input.click();
}

const typing = () => document.activeElement?.matches("input, textarea, select") ?? false;

const command = (c: Command) => () => void run(c);

const commands: Record<string, () => void> = {
  new: () => void newDocument(),
  "open-sample": () => void open(`Sample ${samples++}`, 4000, 3000, 1000),
  "close-tab": () => tabs.active !== null && closeTab(tabs.active),
  "zoom-in": () => zoomMiddle((z) => View.step(z, 1)),
  "zoom-out": () => zoomMiddle((z) => View.step(z, -1)),
  fit: () => look((_, doc) => View.fit(doc, stageSize())),
  "actual-size": () => zoomMiddle(() => 1),
  "next-tab": () => show(Tabs.turn(tabs, 1)),
  "previous-tab": () => show(Tabs.turn(tabs, -1)),
  "pixel-preview": () => {
    pixelPreview = !pixelPreview;
    core.redraw();
  },
  rulers: () => {
    work.classList.toggle("no-rulers");
    core.redraw();
  },
  theme: () => setTheme(!dark),
  grid: () => run({ cmd: "setSettings", showGrid: !current()?.state?.showGrid }),
  "snap-grid": () => run({ cmd: "setSettings", snapGrid: !current()?.state?.snapGrid }),
  snap: () => run({ cmd: "setSettings", snap: !current()?.state?.snap }),
  "clear-guides": command({ cmd: "clearGuides" }),
  undo: () => (typing() ? document.execCommand("undo") : run({ cmd: "undo" })),
  redo: () => (typing() ? document.execCommand("redo") : run({ cmd: "redo" })),
  "select-all": () => (typing() ? document.execCommand("selectAll") : run({ cmd: "selectAll" })),
  deselect: command({ cmd: "deselect" }),
  duplicate: command({ cmd: "duplicate" }),
  delete: command({ cmd: "delete" }),
  group: command({ cmd: "group" }),
  ungroup: command({ cmd: "ungroup" }),
  "to-front": command({ cmd: "arrange", to: "front" }),
  forward: command({ cmd: "arrange", to: "forward" }),
  backward: command({ cmd: "arrange", to: "backward" }),
  "to-back": command({ cmd: "arrange", to: "back" }),
  "align-left": command({ cmd: "align", to: "left" }),
  "align-center": command({ cmd: "align", to: "center" }),
  "align-right": command({ cmd: "align", to: "right" }),
  "align-top": command({ cmd: "align", to: "top" }),
  "align-middle": command({ cmd: "align", to: "middle" }),
  "align-bottom": command({ cmd: "align", to: "bottom" }),
  "distribute-across": command({ cmd: "distribute", vertical: false }),
  "distribute-down": command({ cmd: "distribute", vertical: true }),
  "flip-horizontal": command({ cmd: "flip", vertical: false }),
  "flip-vertical": command({ cmd: "flip", vertical: true }),
  "rotate-right": command({ cmd: "rotate", degrees: 90 }),
  "rotate-left": command({ cmd: "rotate", degrees: -90 }),
  "canvas-size": () => void canvasSize(),
  "place-image": chooseImage,
  "trim-canvas": command({ cmd: "trimCanvas" }),
  "add-layer": command({ cmd: "addLayer" }),
  "add-sublayer": command({ cmd: "addSublayer" }),
  "delete-row": () => {
    const active = current()?.layers?.find((r) => r.active);
    if (active) run({ cmd: "deleteNode", id: active.id });
  },
};

toolbar(tools, setTool);
for (const b of document.querySelectorAll<HTMLButtonElement>("[data-command]")) {
  b.onclick = () => commands[b.dataset.command!]();
}

// Pointer position within the stage.
const local = (event: { clientX: number; clientY: number }) => {
  const box = stage.getBoundingClientRect();
  return [event.clientX - box.left, event.clientY - box.top] as const;
};
const inDocument = (event: { clientX: number; clientY: number }, view: View.View) => {
  const [x, y] = local(event);
  return [(x - view.x) / view.zoom, (y - view.y) / view.zoom] as const;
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

let space = false;
/** What the held pointer is doing. */
let dragging: { pointer: number; pan: boolean } | null = null;

function pointer(phase: number, event: MouseEvent) {
  const doc = current();
  if (!doc) return;
  const [x, y] = inDocument(event, doc.view);
  call("pointer", [phase, x, y, event.shiftKey, event.altKey, doc.view.zoom]);
}

async function eyedrop(event: PointerEvent) {
  const [x, y] = local(event);
  const color = await core.call<Uint8Array>("pick", [x * devicePixelRatio, y * devicePixelRatio]);
  if (color.length !== 4) return;
  run({ cmd: event.altKey ? "setStroke" : "setFill", paint: { type: "solid", color: [...color] } });
}

stage.addEventListener("pointerdown", (event) => {
  if (event.target instanceof HTMLTextAreaElement) return;
  (document.activeElement as HTMLElement | null)?.blur();
  const pan = event.button === 1 || (event.button === 0 && (space || tool === "hand"));
  if (event.button !== 0 && !pan) return;
  event.preventDefault();
  if (!pan && tool === "eyedropper") return void eyedrop(event);
  if (!pan && tool === "zoom") {
    return look((view) => View.zoomTo(view, View.step(view.zoom, event.altKey ? -1 : 1), ...local(event)));
  }
  dragging = { pointer: event.pointerId, pan };
  stage.setPointerCapture(event.pointerId);
  if (!pan) pointer(0, event);
});
stage.addEventListener("pointermove", (event) => {
  if (event.pointerId !== dragging?.pointer) return;
  if (dragging.pan) look((view) => View.pan(view, event.movementX, event.movementY));
  else pointer(1, event);
});
for (const type of ["pointerup", "pointercancel"] as const) {
  stage.addEventListener(type, (event) => {
    if (event.pointerId !== dragging?.pointer) return;
    if (!dragging.pan) pointer(2, event);
    dragging = null;
  });
}
stage.addEventListener("dblclick", (event) => {
  if (!LOCAL.has(tool) && !(event.target instanceof HTMLTextAreaElement)) pointer(3, event);
});

stage.addEventListener("contextmenu", (event) => {
  event.preventDefault();
  const s = current()?.state?.selection;
  popup(event.clientX, event.clientY, [
    ["Paste", () => commands.paste?.()],
    ...(s
      ? ([
          ["Cut", () => run({ cmd: "cut" })],
          ["Copy", () => run({ cmd: "copy" })],
          ["Duplicate", commands.duplicate],
          ["Delete", commands.delete],
          null,
          ["Bring to front", commands["to-front"]],
          ["Send to back", commands["to-back"]],
          s.count > 1 ? ["Group", commands.group] : ["Ungroup", commands.ungroup],
        ] as ([string, () => void] | null)[])
      : ([["Select all", commands["select-all"]], ["Canvas size…", commands["canvas-size"]]] as [string, () => void][])),
  ]);
});
commands.paste = command({ cmd: "paste" });

// Dragging out of a ruler makes a guide where the pointer is released.
for (const [id, vertical] of [["ruler-x", false], ["ruler-y", true]] as const) {
  const ruler = element(id);
  ruler.addEventListener("pointerdown", (event) => ruler.setPointerCapture(event.pointerId));
  ruler.addEventListener("pointerup", (event) => {
    const doc = current();
    if (!doc) return;
    const [x, y] = local(event);
    if (x < 0 || y < 0 || x > stage.clientWidth || y > stage.clientHeight) return;
    const at = inDocument(event, doc.view);
    run({ cmd: "addGuide", vertical, position: vertical ? at[0] : at[1] });
  });
}

addEventListener("keydown", (event) => {
  if (typing() || document.querySelector("dialog[open]")) return;
  if (event.code === "Space") {
    event.preventDefault();
    space = true;
    stage.classList.add("panning");
    return;
  }
  if (event.metaKey || event.ctrlKey) return;
  const step = event.shiftKey ? 10 : 1;
  const nudge: Record<string, [number, number]> = {
    ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step],
  };
  const chosen = TOOLS.find((t) => t.keys.includes(event.key.toLowerCase()));
  if (event.key === "Backspace" || event.key === "Delete") run({ cmd: "delete" });
  else if (event.key === "Escape") run({ cmd: "escape" });
  else if (event.key === "Enter") run({ cmd: "enter" });
  else if (nudge[event.key]) run({ cmd: "nudge", dx: nudge[event.key][0], dy: nudge[event.key][1] });
  else if (chosen) setTool(chosen.id);
  else return;
  event.preventDefault();
});
const releaseSpace = () => {
  space = false;
  stage.classList.remove("panning");
};
addEventListener("keyup", (event) => event.code === "Space" && releaseSpace());
addEventListener("blur", releaseSpace);

// The Edit menu's standard items arrive as these events.
for (const type of ["copy", "cut", "paste"] as const) {
  document.addEventListener(type, (event) => {
    if (typing()) return;
    event.preventDefault();
    // A picture copied in another app takes precedence.
    const files = type === "paste" ? [...(event.clipboardData?.files ?? [])] : [];
    if (files.length) void placeFiles(files);
    else run({ cmd: type });
  });
}

addEventListener("dragover", (event) => {
  if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
});
addEventListener("drop", (event) => {
  const files = [...(event.dataTransfer?.files ?? [])];
  if (!files.length) return;
  event.preventDefault();
  void placeFiles(files);
});

new ResizeObserver(() => core.redraw()).observe(stage);
// The pixel ratio changes when the window moves to another kind of screen.
function watchRatio() {
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener(
    "change",
    () => {
      core.redraw();
      watchRatio();
    },
    { once: true },
  );
}
watchRatio();

const prefersLight = matchMedia("(prefers-color-scheme: light)");
prefersLight.addEventListener("change", () => setTheme(!prefersLight.matches));
setTheme(!prefersLight.matches);
setToolButton("select");

listen<string>("menu", (event) => commands[event.payload]?.()).catch(
  (error) => (status.textContent = `Menus are not connected: ${error}`),
);

open(`Untitled ${untitled++}`, 1920, 1080, 0);
listFonts()
  .then(() => loadFont(core, "Helvetica Neue"))
  .catch(report);
