import { chooseLanguage, language, LANGUAGES, t, translateMessage, translatePage } from "./i18n.ts";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { findTool, showHelp } from "./help";
import { forget, keepDays, keepDiscarded, pickDiscarded, read as readDiscarded, tidy as tidyDiscarded } from "./discarded";
import { listen } from "@tauri-apps/api/event";
import { findPanel, spellingPanel, type Mistake } from "./find";
import { print, type PrintPage } from "./print";
import { Core } from "./core";
import { ask, choose, popup } from "./dialogs";
import { commandsPanel, runJob } from "./commands";
import { askExport, defaults, extensionOf } from "./export";
import { button, check, h, number, select } from "./dom";
import * as Files from "./files";
import { defaultFamily, families, listFonts, loadFont, USUAL } from "./fonts";
import { Layers } from "./layers";
import { aiControl, serveAgents } from "./mcp";
import { sheetDialog } from "./sheet";
import { locked, properties } from "./properties";
import * as Ants from "./ants";
import { drawRuler, RULER } from "./rulers";
import { sizeDialog } from "./size-dialog";
import { asUnit, inUnit, NAMES, pixelsPer, type Unit } from "./units";
import * as Tabs from "./tabs";
import { editText, type Editor, type TextRange } from "./text-editor";
import { arrangePanels, setUpPanels } from "./panels";
import { applyShortcuts, editShortcuts, menuItem } from "./shortcuts";
import { setUpLibrary } from "./library";
import { keepSettings } from "./settings";
import { timeline } from "./timeline";
import { canMakeVideo, video } from "./mp4";
import { customize, painting, stopPainting } from "./customize";
import { pickTemplate } from "./template-picker";
import { PPI, sizeOf, template, TEMPLATES } from "./templates";
import { LOCAL, savedKeys, setKeys, showTool, toolbar, TOOLS } from "./toolbar";
import type { Command, State, Color } from "./types";
import * as View from "./view";

type Doc = View.Size & {
  id: number;
  name: string;
  view: View.View;
  state: State | null;
  /** The file it is saved in, if it has been. */
  path: string | null;
  /** The revision last saved, and last autosaved. */
  saved: number;
  autosaved: number;
  /** Names this drawing's autosave. */
  key: string;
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
let tool = "select";
let pixelPreview = false;
let dark = true;
let editor: Editor | null = null;
/** What was selected when typing last ended, for styling just those characters. */
let picked: TextRange | null = null;
const thumbnails = new Map<number, HTMLCanvasElement>();

const current = () => tabs.items.find((t) => t.id === tabs.active);
const stageSize = (): View.Size => ({ width: stage.clientWidth, height: stage.clientHeight });
const report = (error: unknown) => (status.textContent = translateMessage(String(error)));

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
    const ppi = doc?.state?.ppi ?? 96;
    status.textContent = doc
      ? `${inUnit(doc.width, unit, ppi)} × ${inUnit(doc.height, unit, ppi)} ${unit} · ${t("{count} objects drawn in {ms} ms", { count: objects, ms: ms.toFixed(0) })}`
      : "";
    const ants = doc?.state?.ants.length ? Ants.path(doc.state.ants, doc.view) : "";
    for (const line of document.querySelectorAll("#ants path")) line.setAttribute("d", ants);
    const per = pixelsPer(unit, ppi);
    drawRuler(element<HTMLCanvasElement>("ruler-x"), false, doc?.view ?? null, per);
    drawRuler(element<HTMLCanvasElement>("ruler-y"), true, doc?.view ?? null, per);
  },
  state: (id, json) => receive(id, JSON.parse(json) as State | null),
  failed: (message) => (status.textContent = t("Drawing stopped: {message}", { message })),
});

/** Sends an engine call for the front document, then redraws. */
function call(method: string, args: unknown[]) {
  const doc = current();
  if (!doc) return Promise.resolve();
  const done = core.call(method, [doc.id, ...args], doc.id).catch(report);
  core.redraw();
  return done;
}

async function run(command: Command) {
  await call("command", [JSON.stringify(command)]);
  // Let other programs paste what was copied, as a picture.
  if (command.cmd === "copy" || command.cmd === "cut") {
    const picture = await core.call<Uint8Array>("copied_picture", []);
    if (picture.length) await Files.copyPicture(picture).catch(report);
  }
}

const layers = new Layers(element("layers"), run, (id) => thumbnails.get(id) ?? null);

function receive(id: number, state: State | null) {
  const doc = tabs.items.find((t) => t.id === id);
  if (!doc || !state) return;
  const committed = doc.state?.revision !== state.revision;
  doc.state = state;
  const turned = doc.state !== null && doc.state.page !== state.page;
  doc.width = state.width;
  doc.height = state.height;
  // A canvas that changed size may have left the window.
  doc.view = turned ? View.fit(doc, stageSize()) : View.keep(doc.view, doc, stageSize());
  if (committed) queueMicrotask(tabNames);
  if (state.layers) doc.layers = state.layers;
  if (state.history) doc.history = state.history;
  if (doc.id !== tabs.active) return;
  showState(doc, state.layers !== null);
  if (committed || turned) {
    refreshThumbnails(doc);
    needFonts(doc);
  }
  if (state.editText) startTyping(doc, state.editText);
  showMeasures(doc, state);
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
  editor = editText(stage, edit, doc.view, (text, range) => {
    editor = null;
    // All or nothing selected means the whole text, which the usual controls cover.
    const part = range.end > range.start && range.end - range.start < [...text].length;
    picked = part ? range : null;
    core.call("set_editing", [doc.id, 0]).catch(report);
    core.call("command", [doc.id, JSON.stringify({ cmd: "setText", id: edit.id, text })], doc.id).catch(report);
    core.redraw();
  });
}

/** Labels for the distances shown while dragging. */
function showMeasures(doc: Doc, state: State) {
  stage.querySelectorAll(".measure").forEach((e) => e.remove());
  for (const m of state.measures) {
    const label = h("div", { className: "measure" }, String(Math.round(m.value * 10) / 10));
    label.style.left = `${((m.from[0] + m.to[0]) / 2) * doc.view.zoom + doc.view.x}px`;
    label.style.top = `${((m.from[1] + m.to[1]) / 2) * doc.view.zoom + doc.view.y}px`;
    stage.append(label);
  }
}

let shownPanel = "";

/** The unit sizes are shown in, kept between runs. */
let unit: Unit = asUnit(localStorage.getItem("unit"));
const units = element<HTMLSelectElement>("units");
units.replaceChildren(...NAMES.map(([value, name]) => h("option", { value, textContent: name })));
units.value = unit;
units.addEventListener("change", () => setUnit(asUnit(units.value)));

function setUnit(next: Unit) {
  unit = next;
  units.value = unit;
  localStorage.setItem("unit", unit);
  const doc = current();
  if (doc) showState(doc, false);
  core.redraw();
}

let shownColors = "";
/** The swatches, for a group or an item of one: clipart, traced pictures and the like. */
async function showCustomize(doc: Doc) {
  const state = doc.state;
  const wanted = state?.selection?.kind === "group" && !state.dragging;
  const key = wanted ? JSON.stringify([doc.id, state.selection, state.revision]) : "";
  if (!wanted) {
    if (!state?.dragging) {
      document.getElementById("customize")?.remove();
      stopPainting();
      shownColors = "";
    }
    return;
  }
  if (key === shownColors) return;
  shownColors = key;
  const colors = JSON.parse(await core.call<string>("colors", [doc.id])) as Color[];
  if (key !== shownColors) return;
  document.getElementById("customize")?.remove();
  element("properties").prepend(customize(colors, run));
}

function showState(doc: Doc, lists: boolean) {
  const state = doc.state;
  if (!state) return;
  if (!LOCAL.has(tool) && state.tool !== tool) setToolButton(state.tool);
  // Rebuilding the panel would take the keyboard away, so only do it when it differs.
  const key = JSON.stringify([doc.id, state.selection, state.fill, state.stroke, state.strokeWidth, state.width,
    state.height, state.background, state.grid, state.showGrid, state.snapGrid, state.snap, families.length, state.tool, state.brushSize, state.hardness,
    state.tolerance, state.brushSoft, state.autoShape, state.nextSides, state.nextPoints, picked, state.reshapeSize, state.retouch, state.strength, state.heal, state.pixelSelection, state.slices, state.ppi, unit]);
  if (key !== shownPanel && !(state.dragging && !state.selection)) {
    shownPanel = key;
    element("properties").replaceChildren(...properties(state, run, families, choosePattern, picked, unit, {
      imageSize: () => void imageSize(),
      pageGrid: () => void pageGrid().catch(report),
      canvasSize: () => void canvasSize(),
    }, chooseHose));
    shownColors = "";
  }
  void showCustomize(doc).catch(report);
  void showTimeline(doc).catch(report);
  if (lists) {
    showPages(state);
    layers.show(doc.layers ?? []);
    showHistory(doc);
  }
}

/** A playing animation: its drawing, the state it started from, and the next step. */
let playing: { doc: number; from: number; timer: number } | null = null;

async function stopPlaying() {
  if (!playing) return;
  clearTimeout(playing.timer);
  const { from, doc } = playing;
  playing = null;
  if (current()?.id === doc) await run({ cmd: "goToState", index: from });
}

function play() {
  const doc = current();
  if (!doc?.state || doc.state.states < 2) return;
  const mine = { doc: doc.id, from: doc.state.state, timer: 0 };
  playing = mine;
  // Each step waits for the state it shows, so that its own delay is used.
  const next = () => {
    const state = current()?.state;
    if (playing !== mine || !state || current()?.id !== mine.doc || state.states < 2) {
      if (playing === mine) playing = null;
      return;
    }
    mine.timer = window.setTimeout(() => {
      void run({ cmd: "goToState", index: (state.state + 1) % state.states }).then(next, report);
    }, state.delay);
  };
  next();
}

/** The strip of frames under the canvas. */
const strip = timeline(element("timeline"), {
  go: (index) => void stopPlaying().then(() => run({ cmd: "goToState", index })),
  move: (from, to) => run({ cmd: "moveState", from, to }),
  add: () => run({ cmd: "addState" }),
  remove: () => run({ cmd: "deleteState" }),
  delay: (ms) => run({ cmd: "setStateDelay", ms }),
  delayAll: (ms) => run({ cmd: "setAllDelays", ms }),
  onion: (on) => run({ cmd: "setOnion", on }),
  play: () => {
    if (playing) void stopPlaying();
    else play();
    const doc = current();
    if (doc) void showTimeline(doc).catch(report);
  },
});

let shownFrames = "";
let shownPictures = "";
let drawnFrames = "";
let pictureTimer = 0;
async function showTimeline(doc: Doc) {
  const state = doc.state;
  if (!state || state.dragging) return;
  const key = JSON.stringify([doc.id, state.revision, state.state, state.states, state.onion, !!playing]);
  if (key === shownFrames) return;
  shownFrames = key;
  const delays = state.states > 1 ? (JSON.parse(await core.call<string>("delays", [doc.id])) as number[]) : [0];
  if (key !== shownFrames) return;
  strip.show({ current: state.state, delays, onion: state.onion, playing: !!playing });
  // Drawing them takes a while, so only when the drawing has changed and has settled. While
  // playing, every step looks like a change: then they are drawn once, if not there yet.
  const frames = JSON.stringify([doc.id, state.states]);
  const changed = JSON.stringify([frames, playing ? "playing" : state.revision]);
  if (state.states < 2 || changed === shownPictures || (playing && frames === drawnFrames)) return;
  shownPictures = changed;
  clearTimeout(pictureTimer);
  pictureTimer = window.setTimeout(() => {
    drawnFrames = frames;
    void strip.draw((index) => core.call<Uint8Array>("frame", [doc.id, index, 96])).catch(report);
  }, 300);
}

/** The page list above the properties. */
function showPages(state: State) {
  // Rebuilding during playback would take the Stop button from under the pointer.
  if (playing && element("pages").querySelector("[data-playing]")) return;
  // One page needs no controls; Modify > New Page brings them.
  if (state.pages.length < 2) return element("pages").replaceChildren();
  element("pages").replaceChildren(
    select(state.pages.map((name, i) => [String(i), name]), String(state.page), (i) =>
      run({ cmd: "goToPage", index: Number(i) }),
    ),
    button("+", t("New page"), () => run({ cmd: "addPage" })),
    button("⋯", t("Page options"), () => {
      const box = element("pages").getBoundingClientRect();
      popup(box.right - 180, box.bottom, [
        [t("Duplicate page"), () => run({ cmd: "duplicatePage" })],
        [t("Rename page…"), () => void renamePage()],
        [state.master ? t("Stop using as master page") : t("Use as master page"), () => run({ cmd: "setMaster", value: !state.master })],
        [t("Delete page"), () => run({ cmd: "deletePage" })],
      ]);
    }),
  );
}

async function makeSymbol() {
  if (!current()?.state?.selection) return void (status.textContent = t("Select something first."));
  const answer = await ask(t("Make symbol"), [{ key: "name", label: t("Name"), value: t("Symbol"), type: "text" }]);
  if (answer) run({ cmd: "makeSymbol", name: answer.name });
}

async function tween() {
  const answer = await ask(
    t("Tween instances"),
    [
      { key: "steps", label: t("Steps"), value: "5" },
      { key: "to", label: t("Put"), value: "states", options: [["states", t("Each in its own frame")], ["here", t("All on this frame")]] },
    ],
    t("Tween"),
  );
  if (answer) await run({ cmd: "tween", steps: Math.max(0, Math.round(Number(answer.steps) || 0)), toStates: answer.to === "states" });
}

async function makeButton() {
  const answer = await ask(t("Make button"), [{ key: "name", label: t("Name"), value: t("Button"), type: "text" }], t("Make"));
  if (answer) await run({ cmd: "makeButton", name: answer.name });
}

async function toolKeys() {
  const chosen = savedKeys();
  const answer = await ask(
    t("Tool keys (empty means the usual key)"),
    TOOLS.map((t) => ({ key: t.id, label: t.name, value: chosen[t.id] ?? "", type: "text" })),
    t("Save"),
  );
  if (!answer) return;
  setKeys(answer);
  toolbar(tools, setTool);
  showTool(tools, tool);
}

async function renamePage() {
  const state = current()?.state;
  if (!state) return;
  const name = state.pages[state.page].replace(/^◇ | ★$/g, "");
  const answer = await ask(t("Rename page"), [{ key: "name", label: t("Name"), value: name, type: "text" }]);
  if (answer) run({ cmd: "renamePage", name: answer.name.trim() });
}

function showHistory(doc: Doc) {
  const at = doc.state?.historyAt ?? 0;
  const entry = (label: string, index: number) => {
    const b = button(t(label), t("Go to this step"), () => run({ cmd: "goTo", at: index }));
    if (index > at) b.className = "undone";
    if (index === at) b.setAttribute("aria-pressed", "true");
    return b;
  };
  element<HTMLButtonElement>("undo").disabled = at === 0;
  element<HTMLButtonElement>("redo").disabled = at >= doc.history.length;
  const record = button(t("Save steps as command…"), t("Turn the latest steps into a script"), () => void recordSteps().catch(report));
  element("history").replaceChildren(entry(t("Start"), 0), ...doc.history.map((label, i) => entry(label, i + 1)), record);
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

const dirty = (doc: Doc) => (doc.state?.revision ?? 0) !== doc.saved;

function tabNames() {
  tabBar.replaceChildren(
    ...tabs.items.map((doc) => {
      const label = dirty(doc) ? `${doc.name} •` : doc.name;
      const name = button(label, doc.path ?? doc.name, () => show({ items: tabs.items, active: doc.id }));
      const x = button("×", t("Close tab (⌘W)"), () => closeTab(doc.id));
      x.className = "close";
      return h("div", { className: "tab", role: "tab", "aria-selected": String(doc.id === tabs.active) }, name, x);
    }),
  );
}

function refresh() {
  tabNames();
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
    for (const id of ["pages", "properties", "layers", "history"]) element(id).replaceChildren();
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

function makeDoc(name: string, width: number, height: number): Doc {
  const size = { width, height };
  return {
    id: nextId++, name, ...size, view: View.fit(size, stageSize()), state: null, layers: [], history: [],
    path: null, saved: 0, autosaved: 0, key: crypto.randomUUID(),
  };
}

/** The font for new text, where the usual one is not installed. */
let textFont = USUAL;
function useTextFont(doc: Doc) {
  if (textFont === USUAL) return;
  core.call("command", [doc.id, JSON.stringify({ cmd: "setText", font: textFont })], doc.id).catch(report);
}

async function open(name: string, width: number, height: number, sampleObjects: number, ppi = 96) {
  const doc = makeDoc(name, width, height);
  core.call("open", [doc.id, width, height, sampleObjects, ppi]).catch(report);
  useTextFont(doc);
  show(Tabs.add(tabs, doc));
}

/** Makes a tab from file contents and returns it with anything worth telling. */
async function openBytes(bytes: Uint8Array, fileName: string) {
  const doc = makeDoc(Files.baseName(fileName), 1, 1);
  const json = await core.call<string>("open_file", [doc.id, bytes, fileName]);
  const report = JSON.parse(json) as { kind: "flare" | "fireworks" | "picture"; warnings: string[] };
  const state = JSON.parse(await core.call<string>("state", [doc.id])) as State;
  Object.assign(doc, { width: state.width, height: state.height });
  doc.view = View.fit(doc, stageSize());
  show(Tabs.add(tabs, doc));
  useTextFont(doc);
  // Said once, on opening; the text panel repeats it for the text picked.
  await needFonts(doc);
  const absent = JSON.parse(await core.call<string>("absent_fonts", [doc.id])) as string[];
  if (absent.length) {
    report.warnings.push(
      t("Not installed on this computer: {fonts}. Another font is used, so lines may break differently.", { fonts: absent.join(", ") }),
    );
  }
  return { doc, ...report };
}

/** Opens a file the person chose. */
async function openPath(file: Files.Chosen) {
  const already = tabs.items.find((d) => d.path === file.path);
  if (already) return show({ items: tabs.items, active: already.id });
  try {
    const { doc, kind, warnings } = await openBytes(await Files.readFile(file.path), file.name);
    // Only a Flare document is saved back to where it came from.
    if (kind === "flare") {
      doc.path = file.path;
      tabNames();
    }
    if (warnings.length) await choose(file.name, warnings.map((w) => translateMessage(w)).join("\n\n"), [t("OK")]);
  } catch (error) {
    await choose(t("Could not open"), `${file.name}\n${String(error)}`, [t("OK")]);
  }
}

/** Opens dropped files, each in its own tab. A drop says only their names, not where they
 * are, so saving one asks where to put it. */
async function openDropped(files: File[]) {
  for (const file of files) {
    try {
      const { warnings } = await openBytes(new Uint8Array(await file.arrayBuffer()), file.name);
      if (warnings.length) await choose(file.name, warnings.map((w) => translateMessage(w)).join("\n\n"), [t("OK")]);
    } catch (error) {
      await choose(t("Could not open"), `${file.name}\n${String(error)}`, [t("OK")]);
    }
  }
}

async function openFiles() {
  for (const file of await Files.pickOpen()) await openPath(file);
}

async function openRecent() {
  const files = await Files.recentFiles();
  if (!files.length) return void choose(t("Open recent"), t("There are no recent files yet."), [t("OK")]);
  popup(...UNDER_MENU, files.map((f) => [f.name, () => void openPath(f)] as [string, () => void]));
}

/** Saves the drawing; false if the person cancelled or it failed. */
async function save(doc: Doc, as = false): Promise<boolean> {
  editor?.finish();
  let path = doc.path;
  let name = doc.name;
  if (!path || as) {
    const chosen = await Files.pickSave(doc.name, "fl.png");
    if (!chosen) return false;
    path = chosen.path;
    name = Files.baseName(chosen.name);
  }
  try {
    await needFonts(doc);
    const revision = doc.state?.revision ?? 0;
    const bytes = await core.call<Uint8Array>("save", [doc.id]);
    await Files.writeFile(path, bytes, true);
    Object.assign(doc, { path, name, saved: revision });
    await Files.autosaveRemove(doc.key);
    tabNames();
    return true;
  } catch (error) {
    await choose(t("Could not save"), String(error), [t("OK")]);
    return false;
  }
}

const FORMATS: [string, string][] = [
  ["png", t("PNG-24")], ["png8", t("PNG-8")], ["jpg", t("JPEG")], ["webp", t("WebP (lossless)")], ["gif", t("GIF")], ["svg", t("SVG")], ["pdf", t("PDF")], ["psd", t("Photoshop (PSD)")],
];

const formatsFor = (doc: Doc): [string, string][] =>
  (doc.state?.states ?? 1) > 1 ? [...FORMATS, ["agif", t("Animated GIF")], ["apng", t("Animated PNG")]] : FORMATS;

/** One "Save As" for everything: the editable drawing, or a finished copy to hand out. */
async function saveAs() {
  const doc = current();
  if (!doc) return;
  const types: [string, string][] = [["flare", t("Flare drawing (editable)")], ...formatsFor(doc)];
  if ((doc.state?.states ?? 1) > 1) types.push(["mp4", t("MP4 video")]);
  const answer = await ask(t("Save As"), [{ key: "type", label: t("Type"), value: "flare", options: types }]);
  if (!answer) return;
  if (answer.type === "flare") await save(doc, true);
  else if (answer.type === "mp4") await saveVideo(doc);
  else await saveCopy(doc, answer.type as ReturnType<typeof defaults>["format"]);
}

/** Makes the selected shapes move, over frames made for them. */
async function addMotion() {
  if (!current()?.state?.selection) {
    return void (await choose(t("Add Motion"), t("Select something first."), [t("OK")]));
  }
  const motions: [string, string][] = [
    ["bounce", t("Bounce")], ["sway", t("Sway")], ["pulse", t("Pulse")], ["spin", t("Spin")], ["flyin", t("Fly in")], ["fade", t("Fade in")],
  ];
  const answer = await ask(t("Add Motion"), [{ key: "motion", label: t("Motion"), value: "bounce", options: motions }]);
  if (!answer) return;
  await run({ cmd: "animate", motion: answer.motion });
  const doc = current();
  if (!doc) return;
  play();
  await showTimeline(doc);
}

async function saveVideo(doc: Doc) {
  if (!canMakeVideo()) return void (await choose(t("MP4 video"), t("This system cannot make video. Use an animated GIF or PNG."), [t("OK")]));
  const answer = await ask(t("MP4 video"), [
    { key: "times", label: t("Times to play"), value: "3" },
    { key: "background", label: t("Background"), value: "#ffffff", options: [["#ffffff", t("White")], ["#000000", t("Black")]] },
  ]);
  if (!answer) return;
  const chosen = await Files.pickSave(doc.name, "mp4");
  if (!chosen) return;
  status.textContent = t("Making the video…");
  try {
    await stopPlaying();
    await needFonts(doc);
    const delays = JSON.parse(await core.call<string>("delays", [doc.id])) as number[];
    // Large canvases are made smaller, to what video players handle.
    const state = doc.state!;
    const side = Math.max(state.width, state.height) > 1920 ? 1920 : 0;
    const pictures = [];
    for (const [i, ms] of delays.entries()) {
      const bytes = await core.call<Uint8Array>("frame", [doc.id, i, side]);
      pictures.push({ image: await createImageBitmap(new Blob([bytes as BlobPart], { type: "image/png" })), ms });
    }
    const times = Math.min(100, Math.max(1, Math.round(Number(answer.times)) || 1));
    await Files.writeFile(chosen.path, await video(pictures, answer.background, times), false);
    status.textContent = t("Exported {name}", { name: chosen.name });
  } catch (error) {
    await choose(t("Could not export"), String(error), [t("OK")]);
  }
}

/** Writes a picture of the drawing. The drawing itself stays unsaved if it was. */
async function saveCopy(doc: Doc, format: ReturnType<typeof defaults>["format"]) {
  editor?.finish();
  await needFonts(doc);
  const answer = await askExport(
    formatsFor(doc),
    (options, scale) => core.call<Uint8Array>("export", [doc.id, JSON.stringify(options), scale]),
    { ...defaults(), format },
  );
  if (!answer) return;
  const { scale, bytes } = answer;
  const chosen = await Files.pickSave(scale === 1 ? doc.name : `${doc.name}@${scale}x`, extensionOf(answer.options.format));
  if (!chosen) return;
  try {
    await Files.writeFile(chosen.path, bytes, false);
    status.textContent = t("Exported {name}", { name: chosen.name });
  } catch (error) {
    await choose(t("Could not export"), String(error), [t("OK")]);
  }
}

async function exportSlices() {
  const doc = current();
  const slices = doc?.state?.slices ?? [];
  if (!doc || !slices.length) return void choose(t("Export slices"), t("Mark out parts of the canvas with the Slice tool first."), [t("OK")]);
  editor?.finish();
  await needFonts(doc);
  // Settings kept in the dialog are in the drawing before the command is answered.
  // Hotspots are only clicked, so they are not written as pictures.
  const rows = slices.map((s, index) => ({ ...s, index })).filter((s) => !s.hotspot);
  if (!rows.length) return void choose(t("Export slices"), t("There are only hotspots here."), [t("OK")]);
  const stored = rows.map((s) => s.optimize);
  let shown = 0;
  const answer = await askExport(
    FORMATS.filter(([f]) => !["svg", "pdf", "psd"].includes(f)),
    (options, scale) => core.call<Uint8Array>("export_slice", [doc.id, rows[shown].index, JSON.stringify(options), scale]),
    stored[0] ?? undefined,
    {
      names: rows.map((s) => s.name),
      stored: (i) => stored[i],
      store: (i, optimize) => {
        stored[i] = optimize;
        void run({ cmd: "optimizeSlice", index: rows[i].index, optimize });
      },
      show: (i) => (shown = i),
    },
  );
  if (!answer) return;
  const folder = await Files.pickFolder();
  if (!folder) return;
  const { options, scale } = answer;
  try {
    for (const [i, { index, name }] of rows.entries()) {
      const chosen = stored[i] ?? options;
      const bytes = await core.call<Uint8Array>("export_slice", [doc.id, index, JSON.stringify(chosen), scale]);
      const suffix = scale === 1 ? "" : `@${scale}x`;
      await Files.writeInFolder(folder.path, `${name}${suffix}.${extensionOf(chosen.format)}`, bytes);
    }
    status.textContent = t("Exported {count} slices to {folder}", { count: rows.length, folder: folder.name });
  } catch (error) {
    await choose(t("Could not export"), String(error), [t("OK")]);
  }
}

/** Writes each page as an HTML file with its picture; linked slices can be clicked. */
async function exportHtml() {
  const doc = current();
  if (!doc) return;
  editor?.finish();
  await needFonts(doc);
  const answer = await choose(
    t("Export HTML prototype"),
    t("Each page becomes an HTML file and a picture in the folder you choose. The first is index.html. Files with the same names are replaced."),
    [t("Choose folder…"), t("Cancel")],
  );
  if (answer === t("Cancel")) return;
  const folder = await Files.pickFolder();
  if (!folder) return;
  try {
    const count = await writePacked(folder, await core.call<Uint8Array>("export_prototype", [doc.id, 1]));
    status.textContent = t("Exported {count} files to {folder}", { count, folder: folder.name });
  } catch (error) {
    await choose(t("Could not export"), String(error), [t("OK")]);
  }
}

/** Writes the files of a packed export into a folder and returns how many there were. */
async function writePacked(folder: Files.Chosen, packed: Uint8Array): Promise<number> {
  const view = new DataView(packed.buffer, packed.byteOffset, packed.byteLength);
  let at = 0;
  const part = () => {
    const length = view.getUint32(at, true);
    at += 4 + length;
    return packed.slice(at - length, at);
  };
  let count = 0;
  while (at < packed.byteLength) {
    const name = new TextDecoder().decode(part());
    await Files.writeInFolder(folder.path, name, part());
    count++;
  }
  return count;
}

/** The slices as an HTML table or as a sprite sheet with its CSS. */
async function exportWebSlices(kind: "table" | "sprites") {
  const doc = current();
  if (!doc) return;
  if (!doc.state?.slices.length) return void choose(t("Export slices"), t("Mark out parts of the canvas with the Slice tool first."), [t("OK")]);
  editor?.finish();
  await needFonts(doc);
  const folder = await Files.pickFolder();
  if (!folder) return;
  try {
    const packed = await core.call<Uint8Array>("export_web_slices", [doc.id, kind, JSON.stringify(defaults()), 1]);
    const count = await writePacked(folder, packed);
    status.textContent = t("Exported {count} files to {folder}", { count, folder: folder.name });
  } catch (error) {
    await choose(t("Could not export"), String(error), [t("OK")]);
  }
}

async function copyAs(method: "selection_svg" | "selection_css", what: string) {
  const doc = current();
  if (!doc) return;
  await needFonts(doc);
  const text = await core.call<string>(method, [doc.id]);
  if (!text) return void (status.textContent = t("Select something to copy first."));
  await Files.copyText(text);
  status.textContent = t("Copied {what}", { what });
}

async function closeTab(id: number) {
  const doc = tabs.items.find((d) => d.id === id);
  if (!doc) return;
  editor?.finish();
  if (dirty(doc)) {
    const answer = await choose(t("Save changes?"), t("“{name}” has changes that are not saved.", { name: doc.name }), [
      t("Save"), t("Don’t save"), t("Cancel"),
    ]);
    if (answer === t("Cancel") || (answer === t("Save") && !(await save(doc)))) return;
  }
  await discard(doc).catch(report);
  core.call("close", [id]).catch(report);
  show(Tabs.close(tabs, id));
}

/** Lets go of a closed drawing's recovery copy. One that was never saved is put aside for a
 * while first, in case closing it was a mistake. */
async function discard(doc: Doc) {
  if (dirty(doc) && keepDays() > 0) {
    const bytes = await core.call<Uint8Array>("autosave", [doc.id]);
    await Files.autosaveWrite(doc.key, doc.name, doc.path, bytes);
    await keepDiscarded(doc.key);
  }
  await Files.autosaveRemove(doc.key);
}

async function recoverClosed() {
  const kept = await pickDiscarded();
  if (!kept) return;
  const { doc } = await openBytes(await readDiscarded(kept.key), `${kept.name}.fl.png`);
  // Unsaved until the person saves it; its recovery copy takes over from the kept one.
  Object.assign(doc, { saved: -1 });
  tabNames();
  await forget(kept.key);
}

async function about() {
  const text = t("Version {version}", { version: await getVersion() });
  await choose(t("About Flare"), `${text}\nAGPL-3.0-or-later\ngithub.com/zitlem/flare`, [t("OK")]);
}

let quitting = false;

async function quit() {
  if (quitting) return;
  quitting = true;
  try {
    editor?.finish();
    const unsaved = tabs.items.filter(dirty);
    if (unsaved.length) {
      const answer = await choose(t("Quit Flare?"), t("Not saved: {names}", { names: unsaved.map((d) => d.name).join(", ") }), [
        t("Save all"), t("Discard changes"), t("Cancel"),
      ]);
      if (answer === t("Cancel")) return;
      if (answer === t("Save all")) for (const doc of unsaved) if (!(await save(doc))) return;
    }
    for (const doc of tabs.items) await discard(doc).catch(report);
    await Files.quit();
  } finally {
    quitting = false;
  }
}

/** Keeps a copy of unsaved work, in case the app or the computer stops. */
async function autosave() {
  for (const doc of tabs.items) {
    const revision = doc.state?.revision ?? 0;
    // Not in the middle of a drag: what is half done is not worth keeping.
    if (!dirty(doc) || revision === doc.autosaved || dragging) continue;
    const bytes = await core.call<Uint8Array>("autosave", [doc.id]);
    await Files.autosaveWrite(doc.key, doc.name, doc.path, bytes);
    doc.autosaved = revision;
  }
}

async function recover() {
  const found = await Files.autosaveList();
  if (!found.length) return false;
  const answer = await choose(
    t("Recover unsaved drawings?"),
    t("Flare stopped with unsaved work: {names}", { names: found.map((f) => f.name).join(", ") }),
    [t("Recover"), t("Discard"), t("Not now")],
  );
  if (answer === t("Discard")) {
    for (const f of found) await keepDiscarded(f.key).catch(() => Files.autosaveRemove(f.key));
  }
  if (answer !== t("Recover")) return false;
  for (const f of found) {
    try {
      const { doc } = await openBytes(await Files.autosaveRead(f.key), `${f.name}.fl.png`);
      // Still unsaved until the person saves it.
      Object.assign(doc, { key: f.key, path: f.path, saved: -1 });
      tabNames();
    } catch (error) {
      await choose(t("Could not recover"), `${f.name}\n${String(error)}`, [t("OK")]);
    }
  }
  return true;
}

/** Changes the front drawing's view. */
function look(change: (view: View.View, doc: Doc) => View.View) {
  const doc = current();
  if (!doc) return;
  doc.view = View.keep(change(doc.view, doc), doc, stageSize());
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
  const size = await sizeDialog({ title: t("New drawing"), confirm: t("Create"), width: 1920, height: 1080, ppi: 96, unit, presets: true, fromLast: true });
  if (!size) return;
  setUnit(size.unit);
  await open(t("Untitled {number}", { number: untitled++ }), size.width, size.height, 0, size.ppi);
}

/** Divides the page into columns and rows with guides, and sets the square grid. */
async function pageGrid() {
  const state = current()?.state;
  if (!state) return;
  const last = JSON.parse(localStorage.getItem("flare.pageGrid") ?? "{}") as Record<string, string>;
  const answer = await ask(t("Page Grid"), [
    { key: "columns", label: t("Columns"), value: last.columns ?? "3" },
    { key: "rows", label: t("Rows"), value: last.rows ?? "3" },
    { key: "margin", label: t("Margin"), value: last.margin ?? "0" },
    { key: "gap", label: t("Gap"), value: last.gap ?? "0" },
    { key: "keep", label: t("Guides already there"), value: "replace", options: [["replace", t("Replace")], ["keep", t("Keep")]] },
    { key: "square", label: t("Square grid size"), value: String(state.grid) },
    { key: "show", label: t("Show square grid"), value: state.showGrid ? "yes" : "no", options: [["no", t("No")], ["yes", t("Yes")]] },
  ]);
  if (!answer) return;
  const { columns, rows, margin, gap } = answer;
  localStorage.setItem("flare.pageGrid", JSON.stringify({ columns, rows, margin, gap }));
  await run({
    cmd: "pageGrid", columns: Math.round(Number(columns) || 0), rows: Math.round(Number(rows) || 0),
    margin: Number(margin) || 0, gap: Number(gap) || 0, keep: answer.keep === "keep",
  });
  await run({ cmd: "setSettings", grid: Number(answer.square) || state.grid, showGrid: answer.show === "yes" });
}

async function canvasSize() {
  const state = current()?.state;
  if (!state) return;
  const size = await sizeDialog({
    title: t("Canvas size"), confirm: t("OK"), width: state.width, height: state.height, ppi: state.ppi, unit,
    anchored: true, pages: state.pages.length > 1, presets: true,
  });
  if (!size) return;
  setUnit(size.unit);
  const { width, height, ppi, anchor, allPages, rotate, keepPrint } = size;
  if (rotate) await run({ cmd: "rotateCanvas", degrees: rotate });
  // To print the same size at another resolution, the artwork grows or shrinks with it.
  const now = current()?.state;
  if (keepPrint && now && ppi !== now.ppi) {
    const by = ppi / now.ppi;
    await run({ cmd: "imageSize", width: Math.round(now.width * by), height: Math.round(now.height * by), ppi, allPages });
  }
  run({ cmd: "setCanvas", width, height, ppi, anchor, allPages });
}

async function imageSize() {
  const state = current()?.state;
  if (!state) return;
  const size = await sizeDialog({
    title: t("Image size"), confirm: t("OK"), width: state.width, height: state.height, ppi: state.ppi, unit,
    scaling: true, pages: state.pages.length > 1,
  });
  if (!size) return;
  setUnit(size.unit);
  const { width, height, ppi, allPages } = size;
  run({ cmd: "imageSize", width, height, ppi, allPages });
}

/** The placeholder under a point of the window, with its box in the drawing. */
async function slotAt(at: { x: number; y: number }) {
  const doc = current();
  if (!doc) return null;
  const found = await core.call<Float64Array | number[]>("slot_at", [doc.id, ...inDocument({ clientX: at.x, clientY: at.y }, doc.view)]);
  return found.length ? { id: found[0], box: Array.from(found).slice(1) } : null;
}

/** Puts a picture into a placeholder, or with `slot` 0 into the selected one. False if none. */
async function fillSlot(slot: number, bytes: Uint8Array, name: string) {
  const doc = current();
  if (!doc) return false;
  const filled = await core.call<boolean>("fill_slot", [doc.id, slot, bytes, name], doc.id).catch((error) => {
    report(error);
    return true;
  });
  core.redraw();
  return filled;
}

/** Places picture files in the front drawing, making one if none is open. Into placeholders
 * first: from the one dropped on or selected, each filling the next empty one. */
async function placeFiles(files: Iterable<File>, at?: { x: number; y: number }) {
  const under = at && (await slotAt(at));
  if (under) await run({ cmd: "select", id: under.id, add: false });
  for (const file of files) {
    if (!current()) await open(t("Untitled {number}", { number: untitled++ }), 1920, 1080, 0);
    const bytes = new Uint8Array(await file.arrayBuffer());
    const name = file.name.replace(/\.[^.]+$/, "") || t("Picture");
    if (!(await fillSlot(0, bytes, name))) await call("place_image", [bytes, name]);
  }
  if (tool !== "select") setTool("select");
}

async function pasteFiles(files: File[]) {
  for (const file of files) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (await fillSlot(0, bytes, t("Picture"))) continue;
    await call("paste_picture", [bytes]);
  }
}

/** A picture to stamp along brush strokes. */
function chooseHose() {
  const input = h("input", { type: "file", accept: "image/png,image/jpeg,image/gif,image/webp" });
  input.onchange = async () => {
    const file = input.files?.[0];
    if (file) await call("add_hose", [new Uint8Array(await file.arrayBuffer())]);
  };
  input.click();
}

async function printDrawing() {
  const doc = current();
  if (!doc) return;
  editor?.finish();
  await needFonts(doc);
  const answer = await ask(
    t("Print"),
    [
      { key: "pages", label: t("Pages"), value: "current", options: [["current", t("This page")], ["all", t("All pages")]] },
      { key: "size", label: t("Size"), value: "actual", options: [["actual", t("Actual size")], ["fit", t("Fit to paper")]] },
    ],
    t("Print…"),
  );
  if (!answer) return;
  const all = JSON.parse(await core.call<string>("print_pages", [doc.id])) as PrintPage[];
  const pages = answer.pages === "all" ? all : all.filter((p) => p.index === doc.state?.page);
  await print(pages.length ? pages : all.slice(0, 1), answer.size === "fit", (page, scale) =>
    core.call<Uint8Array>("print_page", [doc.id, page.index, scale]),
  );
}

/** Carries a script out on the front drawing; its changes are one step. */
async function runScript(source: string): Promise<string> {
  const doc = current();
  if (!doc) return t("Open a drawing first.");
  editor?.finish();
  const bytes = await core.call<Uint8Array>("snapshot", [doc.id]);
  const selection = await core.call<string>("selected", [doc.id]);
  const outcome = await runJob({ bytes, selection, source });
  if (outcome.failed) return outcome.failed;
  const result = JSON.parse(outcome.report) as { log: string[]; error: string | null };
  if (result.error) return [...result.log, t("Stopped, nothing was changed: {error}", { error: translateMessage(result.error) })].join("\n");
  // The drawing may have been closed or changed while the script ran.
  const now = await core.call<Uint8Array>("snapshot", [doc.id]).catch(() => null);
  if (!now || !sameBytes(now, bytes)) return t("The drawing changed while the script ran, so its result was not used.");
  await core.call("apply_snapshot", [doc.id, outcome.bytes, outcome.selection], doc.id);
  core.redraw();
  return [...result.log, t("Done.")].join("\n");
}

const sameBytes = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);

async function recordSteps() {
  const doc = current();
  if (!doc) return;
  const answer = await ask(t("Save steps as command"), [{ key: "count", label: t("Latest steps"), value: "1" }], t("Make script"));
  if (!answer) return;
  const count = Math.max(1, Math.round(Number(answer.count) || 1));
  commandsPanel(runScript, await core.call<string>("history_script", [doc.id, count]));
}

/** Asked for from the menu; nothing is checked otherwise. */
async function checkUpdates() {
  const found = await invoke<{ on: boolean; version: string | null; notes: string | null }>("check_for_update");
  const title = t("Check for Updates");
  if (!found.on) return void (await choose(title, t("Updates are not set up in this build of Flare."), [t("OK")]));
  if (!found.version) return void (await choose(title, t("Flare is up to date."), [t("OK")]));
  // Installing may close the app.
  if (tabs.items.some(dirty)) {
    return void (await choose(title, t("Version {version} is available. Save your drawings first, then check again.", { version: found.version }), [t("OK")]));
  }
  const question = `${t("Version {version} is available.", { version: found.version })}\n${found.notes ?? ""}`;
  if ((await choose(title, question, [t("Install"), t("Not now")])) !== t("Install")) return;
  await invoke("install_update");
  await choose(title, t("Installed. Quit Flare and open it again to use the new version."), [t("OK")]);
}

async function pickLanguage() {
  const answer = await ask(t("Language"), [{ key: "code", label: t("Language"), value: language(), options: LANGUAGES }], t("Apply"));
  if (!answer || answer.code === language()) return;
  chooseLanguage(answer.code);
  await choose(t("Language"), t("The language changes the next time Flare starts."), [t("OK")]);
}

async function checkSpelling() {
  const doc = current();
  if (!doc) return;
  editor?.finish();
  await spellingPanel({
    texts: async () => JSON.parse(await core.call<string>("texts", [doc.id])) as [number, string][],
    check: (text) => invoke<Mistake[]>("check_spelling", { text }),
    show: (id) => run({ cmd: "select", id, add: false }),
    change: (id, text) => run({ cmd: "setText", id, text }),
  });
}

function choosePattern() {
  const input = h("input", { type: "file", accept: "image/png,image/jpeg,image/gif,image/webp,image/svg+xml" });
  input.onchange = async () => {
    const file = input.files?.[0];
    if (file) await call("add_pattern", [new Uint8Array(await file.arrayBuffer())]);
  };
  input.click();
}

function chooseImage() {
  const input = h("input", { type: "file", accept: "image/png,image/jpeg,image/gif,image/webp,image/svg+xml,.psd,.pdf,.ai", multiple: true });
  input.onchange = () => void placeFiles(input.files ?? []);
  input.click();
}

/** Where a list asked for from the menu bar opens: the corner nearest the File menu. */
const UNDER_MENU = [8, 6] as const;

async function toggleFullScreen() {
  const window = getCurrentWindow();
  await window.setFullscreen(!(await window.isFullscreen()));
}

/** Every tool and menu item, to be found by name. */
async function openFinder() {
  const items = await invoke<{ menu: string; id: string; text: string; usual: string }[]>("menu_shortcuts");
  findTool([
    ...TOOLS.map((x) => ({ name: x.name, where: t("Tool"), keys: (x.keys[0] ?? "").toUpperCase(), run: () => setTool(x.id) })),
    ...items
      .filter((i) => i.id !== "find-tool" && commands[i.id])
      .map((i) => ({ name: t(i.text), where: t(i.menu), keys: i.usual, run: () => commands[i.id]() })),
  ]);
}

const typing = () => document.activeElement?.matches("input, textarea, select") ?? false;

const command = (c: Command) => () => void run(c);

const commands: Record<string, () => void> = {
  "ai-control": () => void aiControl().catch(report),
  new: () => void newDocument(),
  about: () => void about().catch(report),
  open: () => void openFiles().catch(report),
  "open-recent": () => void openRecent().catch(report),
  save: () => {
    const doc = current();
    if (doc) void save(doc);
  },
  "save-as": () => void saveAs().catch(report),
  "export-slices": () => void exportSlices().catch(report),
  "add-hotspot": command({ cmd: "sliceSelection", hotspot: true }),
  "add-slice": command({ cmd: "sliceSelection", hotspot: false }),
  find: () => findPanel(run, (message) => (status.textContent = message)),
  spelling: () => void checkSpelling().catch(report),
  "make-button": () => void makeButton().catch(report),
  tween: () => void tween().catch(report),
  print: () => void printDrawing().catch(report),
  commands: () => commandsPanel(runScript),
  language: () => void pickLanguage().catch(report),
  "check-updates": () => void checkUpdates().catch(report),
  "export-table": () => void exportWebSlices("table").catch(report),
  "export-sprites": () => void exportWebSlices("sprites").catch(report),
  "export-html": () => void exportHtml().catch(report),
  "copy-svg": () => void copyAs("selection_svg", t("SVG")).catch(report),
  "copy-css": () => void copyAs("selection_css", t("CSS")).catch(report),
  quit: () => void quit().catch(report),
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
  union: command({ cmd: "combine", op: "union" }),
  subtract: command({ cmd: "combine", op: "subtract" }),
  intersect: command({ cmd: "combine", op: "intersect" }),
  exclude: command({ cmd: "combine", op: "exclude" }),
  "outline-stroke": command({ cmd: "outlineStroke" }),
  join: command({ cmd: "join" }),
  "attach-text": command({ cmd: "attachText" }),
  "detach-text": command({ cmd: "detachText" }),
  "tool-keys": () => void toolKeys().catch(report),
  "menu-keys": () => void editShortcuts().catch(report),
  "zoom-step": () => void chooseZoomStep().catch(report),
  "coloring-page": () => void makeColouringPage().catch(report),
  "new-template": () => void newFromTemplate().catch(report),
  trace: () => void tracePicture().catch(report),
  panels: () => void arrangePanels().catch(report),
  "new-bitmap": command({ cmd: "newBitmap" }),
  "add-mask": command({ cmd: "addMask" }),
  "flatten-bitmap": command({ cmd: "flattenToBitmap" }),
  "convert-to-path": command({ cmd: "convertToPath" }),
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
  "page-grid": () => void pageGrid().catch(report),
  "space-auto": command({ cmd: "spaceEvenly", direction: null }),
  "space-across": command({ cmd: "spaceEvenly", direction: "across" }),
  "space-down": command({ cmd: "spaceEvenly", direction: "down" }),
  "find-tool": () => void openFinder().catch(report),
  "recover-closed": () => void recoverClosed().catch(report),
  help: () => showHelp(),
  fullscreen: () => void toggleFullScreen().catch(report),
  "canvas-right": command({ cmd: "rotateCanvas", degrees: 90 }),
  "canvas-left": command({ cmd: "rotateCanvas", degrees: 270 }),
  "sticker-sheet": () => void stickerSheet().catch(report),
  "make-placeholder": command({ cmd: "makePlaceholder" }),
  "fill-all": command({ cmd: "fillAll" }),
  "empty-placeholder": command({ cmd: "emptyPlaceholder" }),
  "restore-boxes": command({ cmd: "restoreBoxes" }),
  "fit-picture": command({ cmd: "setSlotFit", fit: "fit" }),
  "fill-box": command({ cmd: "setSlotFit", fit: "fill" }),
  "image-size": () => void imageSize(),
  "place-image": chooseImage,
  "trim-canvas": command({ cmd: "trimCanvas" }),
  "add-layer": command({ cmd: "addLayer" }),
  "add-page": command({ cmd: "addPage" }),
  "add-frame": command({ cmd: "addState" }),
  motion: () => void addMotion().catch(report),
  "make-mask": command({ cmd: "makeMask" }),
  "make-symbol": () => void makeSymbol().catch(report),
  "place-symbol": () => {
    const symbols = current()?.state?.symbols ?? [];
    if (!symbols.length) return void (status.textContent = t("There are no symbols yet."));
    popup(...UNDER_MENU, symbols.map(([symbol, name]) => [name, () => void run({ cmd: "placeSymbol", symbol })]));
  },
  "add-sublayer": command({ cmd: "addSublayer" }),
  "row-front": () => layers.arrange("front"),
  "row-up": () => layers.arrange("forward"),
  "row-down": () => layers.arrange("backward"),
  "row-back": () => layers.arrange("back"),
  "row-duplicate": () => layers.duplicate(),
  "row-merge": () => layers.mergeDown(),
  "delete-row": () => {
    const active = current()?.layers?.find((r) => r.active);
    if (active) run({ cmd: "deleteNode", id: active.id });
  },
};

setKeys(savedKeys());
setUpPanels();
applyShortcuts().catch(report);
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

async function newFromTemplate() {
  const answer = await pickTemplate();
  if (!answer) return;
  const name = TEMPLATES.find(([id]) => id === answer.kind)![1];
  const bytes = new TextEncoder().encode(template(answer.kind, answer.paper, answer.palette));
  await openBytes(bytes, `${name}.svg`);
  const [width, height] = sizeOf(answer.kind, answer.paper);
  run({ cmd: "setCanvas", width, height, ppi: PPI });
}

/** Puts an SVG piece on the drawing and turns to the pointer tool, ready to move it. */
function placeArt(svg: string, name: string, at?: { x: number; y: number }, scene?: boolean) {
  const doc = current();
  if (!doc) return;
  setTool("select");
  if (scene) return void call("place_scene", [new TextEncoder().encode(svg), name]);
  if (!scene) void intoSlot(svg, name, at).then((filled) => filled || loose(doc, svg, name, at, scene));
  else loose(doc, svg, name, at, scene);
}

/** A piece dropped on a placeholder, or clicked with one selected, goes into it. */
async function intoSlot(svg: string, name: string, at?: { x: number; y: number }) {
  const under = at ? await slotAt(at) : null;
  if (at && !under) return false;
  const bytes = svg.startsWith("data:")
    ? Uint8Array.from(atob(svg.slice(svg.indexOf(",") + 1)), (c) => c.charCodeAt(0))
    : new TextEncoder().encode(svg);
  return fillSlot(under?.id ?? 0, bytes, name);
}

function loose(doc: Doc, svg: string, name: string, at?: { x: number; y: number }, scene?: boolean) {
  const [x, y] = at ? inDocument({ clientX: at.x, clientY: at.y }, doc.view) : [NaN, NaN];
  const [cx, cy] = scene ? [doc.width / 2, doc.height / 2] : [x, y];
  // A texture is a picture; everything else is shapes.
  if (svg.startsWith("data:")) {
    const bytes = Uint8Array.from(atob(svg.slice(svg.indexOf(",") + 1)), (c) => c.charCodeAt(0));
    return void call("place_image", [bytes, name]);
  }
  void call("place_art", [new TextEncoder().encode(svg), name, cx, cy]).then(() => (scene ? run({ cmd: "arrange", to: "back" }) : undefined));
}

keepSettings();

/** Lights up the placeholder that a dragged piece would go into. */
let dropTarget: HTMLElement | null = null;
let dragged: { x: number; y: number } | null = null;
async function showDropTarget(at: { x: number; y: number } | null) {
  dragged = at;
  const under = at && (await slotAt(at));
  const doc = current();
  // The drag may have ended, or moved on, while the engine was asked.
  if (!under || !doc || dragged !== at) {
    if (!under || dragged === null) dropTarget?.remove();
    return;
  }
  dropTarget ??= h("div", { id: "drop-target" });
  const [x0, y0, x1, y1] = under.box;
  Object.assign(dropTarget.style, {
    left: `${doc.view.x + x0 * doc.view.zoom}px`, top: `${doc.view.y + y0 * doc.view.zoom}px`,
    width: `${(x1 - x0) * doc.view.zoom}px`, height: `${(y1 - y0) * doc.view.zoom}px`,
  });
  stage.append(dropTarget);
}

/** Waits for a rectangle to be dragged on the canvas, in drawing pixels; Escape gives up. */
function drawArea(): Promise<[number, number, number, number] | null> {
  const doc = current();
  if (!doc) return Promise.resolve(null);
  status.textContent = t("Drag a rectangle for the sheet, or press Escape.");
  return new Promise((resolve) => {
    const box = h("div", { id: "drop-target" });
    let from: readonly [number, number] | null = null;
    const events = ["pointerdown", "pointermove", "pointerup", "keydown"] as const;
    const done = (area: [number, number, number, number] | null) => {
      for (const type of events) removeEventListener(type, watch, true);
      box.remove();
      status.textContent = "";
      resolve(area);
    };
    const watch = (event: Event) => {
      if (event instanceof KeyboardEvent) {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        return done(null);
      }
      const pointer = event as PointerEvent;
      if (event.type === "pointerdown") {
        if (!stage.contains(event.target as Node)) return done(null);
        from = local(pointer);
      }
      if (!from) return;
      event.preventDefault();
      event.stopPropagation();
      const to = local(pointer);
      const [x, y, w, h_] = [Math.min(from[0], to[0]), Math.min(from[1], to[1]), Math.abs(to[0] - from[0]), Math.abs(to[1] - from[1])];
      Object.assign(box.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h_}px` });
      stage.append(box);
      if (event.type !== "pointerup") return;
      const { zoom } = doc.view;
      done(w > 4 && h_ > 4 ? [(x - doc.view.x) / zoom, (y - doc.view.y) / zoom, w / zoom, h_ / zoom] : null);
    };
    for (const type of events) addEventListener(type, watch, true);
  });
}

async function stickerSheet() {
  const state = current()?.state;
  if (!state) return;
  const picked = state.selection;
  const editing = picked?.holder?.type === "sheet" ? picked.holder : null;
  const answer = await sheetDialog({
    width: state.width, height: state.height, ppi: state.ppi, unit, editing,
    selection: picked && !picked.holder ? picked : null,
  });
  if (!answer) return;
  let area: [number, number, number, number] | null = null;
  if (answer.area === "draw") {
    area = await drawArea();
    if (!area) return;
    // Drawn on empty canvas, it is a new sheet unless one was being changed.
  } else if (answer.area === "selection" && picked) {
    area = [picked.x, picked.y, picked.width, picked.height];
  } else if (answer.area === "page" && editing) {
    area = [0, 0, state.width, state.height];
  }
  if (answer.paper) {
    const [width, height] = answer.paper;
    await run({ cmd: "setCanvas", width, height, ppi: 300 });
  }
  await run({ cmd: "stickerSheet", layout: answer.layout, area });
  setTool("select");
}

const addToLibrary = setUpLibrary(element("library"), stage, placeArt, () => {
  const state = current()?.state;
  return state ? { width: state.width, height: state.height } : undefined;
}, showDropTarget);
element<HTMLButtonElement>("library-add").onclick = () => void addSelectionToLibrary().catch(report);
async function addSelectionToLibrary() {
  const doc = current();
  if (!doc) return;
  const svg = await core.call<string>("selection_svg", [doc.id]);
  if (!svg) return void (await choose(t("Library"), t("Select the shapes to save first."), [t("OK")]));
  const answer = await ask(t("Add to Library"), [{ key: "name", label: t("Name"), value: doc.state?.selection?.name || t("Picture"), type: "text" }]);
  if (!answer) return;
  try {
    await addToLibrary(answer.name, svg);
  } catch {
    await choose(t("Library"), t("Could not save"), [t("OK")]);
  }
}

/** Turns the selected picture into shapes. */
async function tracePicture() {
  const picked = current()?.state?.selection;
  if (picked?.count !== 1 || !["image", "bitmap"].includes(picked.kind)) {
    return void (await choose(t("Picture to Shapes"), t("Select one picture first."), [t("OK")]));
  }
  const colors: [string, string][] = [
    ["0", t("Black lines (a drawing on paper)")],
    ...[4, 8, 16, 32, 64].map((n) => [String(n), t("{count} colours", { count: n })] as [string, string]),
  ];
  const answer = await ask(t("Picture to Shapes"), [
    { key: "colors", label: t("Colours"), value: "8", options: colors },
    { key: "shading", label: t("Shading"), value: "gradients", options: [["gradients", t("Gradients")], ["flat", t("Flat colours")]] },
    { key: "background", label: t("Background"), value: "keep", options: [["keep", t("Keep")], ["remove", t("Remove")]] },
  ]);
  if (!answer) return;
  status.textContent = t("Tracing the picture…");
  await call("trace", [Number(answer.colors), answer.shading === "gradients", answer.background === "remove"]);
}

/** Opens a copy of the drawing as black outlines on white, leaving the original alone. */
async function makeColouringPage() {
  const doc = current();
  if (!doc) return;
  const field = {
    key: "width", label: t("Lines"), value: "4",
    options: [["3", t("Thin")], ["4", t("Medium")], ["7", t("Thick")]] as [string, string][],
  };
  const answer = await ask(t("Make Colouring Page"), [field]);
  if (!answer) return;
  const bytes = await core.call<Uint8Array>("save", [doc.id]);
  const copy = await openBytes(bytes, `${t("{name} colouring", { name: doc.name })}.fl.png`);
  run({ cmd: "coloringPage", width: Number(answer.width) });
  if (copy.warnings.length) await choose(copy.doc.name, copy.warnings.map((w) => translateMessage(w)).join("\n\n"), [t("OK")]);
}

const ZOOM_STORE = "flare.zoomStep";
let wheelStep = View.zoomStep(Number(localStorage.getItem(ZOOM_STORE) ?? View.ZOOM_STEP));
async function chooseZoomStep() {
  const answer = await ask(t("Zoom step for the mouse wheel"), [{ key: "step", label: t("Percent"), value: String(wheelStep) }]);
  if (!answer) return;
  wheelStep = View.zoomStep(Number(answer.step));
  localStorage.setItem(ZOOM_STORE, String(wheelStep));
}

stage.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) {
      const factor = View.wheelZoom(event.deltaY, wheelStep);
      look((view) => View.zoomTo(view, view.zoom * factor, ...local(event)));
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
  call("pointer", [phase, x, y, event.shiftKey, event.altKey, locked(), doc.view.zoom]);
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
  if (!pan && painting && tool === "select") {
    const doc = current();
    if (!doc) return;
    const [x, y] = inDocument(event, doc.view);
    return void run({ cmd: "recolorAt", x, y, to: painting });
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

// The web view's own menu (Back, Refresh, Print) belongs to a browser, not to Flare. Text fields
// keep it for cut and paste.
addEventListener("contextmenu", (event) => {
  const at = event.target;
  if (!(at instanceof HTMLTextAreaElement || (at instanceof HTMLInputElement && ["text", "search", "number"].includes(at.type)))) {
    event.preventDefault();
  }
});

stage.addEventListener("contextmenu", async (event) => {
  event.preventDefault();
  const s = current()?.state?.selection;
  // A box under the pointer can be taken out without going into its sheet.
  const under = await slotAt({ x: event.clientX, y: event.clientY });
  popup(event.clientX, event.clientY, [
    ...(under
      ? ([
          [t("Delete picture, keep the box"), () => void run({ cmd: "select", id: under.id, add: false }).then(() => run({ cmd: "emptyPlaceholder" }))],
          [t("Remove this box"), () => void run({ cmd: "removeBox", id: under.id })],
          null,
        ] as ([string, () => void] | null)[])
      : []),
    [t("Paste"), () => commands.paste?.()],
    ...(s
      ? ([
          [t("Cut"), () => run({ cmd: "cut" })],
          [t("Copy"), () => run({ cmd: "copy" })],
          [t("Duplicate"), commands.duplicate],
          [t("Delete"), commands.delete],
          null,
          [t("Bring to front"), commands["to-front"]],
          [t("Send to back"), commands["to-back"]],
          s.count > 1 ? [t("Group"), commands.group] : [t("Ungroup"), commands.ungroup],
          ...(s.count > 1
            ? ([
                [t("Space evenly on page"), commands["space-auto"]],
                [t("Space evenly across"), commands["space-across"]],
                [t("Space evenly down"), commands["space-down"]],
              ] as [string, () => void][])
            : []),
          null,
          [t("Convert to Path"), commands["convert-to-path"]],
          ...(s.holder
            ? ([
                [t("Insert picture…"), commands["place-image"]],
                [t("Fit whole picture"), commands["fit-picture"]],
                [t("Fill the box"), commands["fill-box"]],
                [t("Fill all placeholders"), commands["fill-all"]],
                [t("Empty placeholder"), commands["empty-placeholder"]],
                [t("Restore removed boxes"), commands["restore-boxes"]],
                ...(s.holder.type === "sheet" ? [[t("Sticker sheet…"), commands["sticker-sheet"]]] : []),
              ] as [string, () => void][])
            : ([[t("Use as placeholder"), commands["make-placeholder"]]] as [string, () => void][])),
          [t("Flatten to bitmap"), commands["flatten-bitmap"]],
          [t("Picture to shapes…"), commands.trace],
          [t("Add motion…"), commands.motion],
        ] as ([string, () => void] | null)[])
      : ([[t("Select all"), commands["select-all"]], [t("Canvas size…"), commands["canvas-size"]], [t("Image size…"), commands["image-size"]]] as [string, () => void][])),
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

// On Windows, Alt on its own moves to the menu bar, which would take an Alt-drag with it.
for (const type of ["keydown", "keyup"] as const) {
  addEventListener(type, (event) => event.key === "Alt" && event.preventDefault(), true);
}

addEventListener("keydown", (event) => {
  if (!navigator.userAgent.includes("Windows")) return;
  if (event.key === "F11") commands.fullscreen();
  else if (event.key === "F1") commands.help();
  else return;
  event.preventDefault();
});

// Ahead of the page's other keys, and of the browser's own such as Ctrl+R.
addEventListener(
  "keydown",
  (event) => {
    const id = event.getModifierState("AltGraph") ? undefined : menuItem(event);
    // A text field does its own undo and select all.
    if (!id || (typing() && ["undo", "redo", "select-all"].includes(id))) return;
    event.preventDefault();
    event.stopPropagation();
    if (!document.querySelector("dialog[open]")) commands[id]?.();
  },
  true,
);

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
  else if (event.key === "Escape" && painting) stopPainting();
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
    if (type !== "paste") return void run({ cmd: type });
    const files = [...(event.clipboardData?.files ?? [])];
    const words = event.clipboardData?.getData("text/plain") ?? "";
    if (files.length) void pasteFiles(files);
    else if (words.trim()) void call("place_text", [words]);
    else void run({ cmd: "paste" });
  });
}

// A file dropped on the tabs, or with nothing open, is opened; on a drawing it is placed in it.
const tabStrip = element("tabs");
const opens = (event: DragEvent) => !current() || (event.target instanceof Node && tabStrip.contains(event.target));
const marksTabs = (event: DragEvent | null) =>
  tabStrip.classList.toggle("dropping", event !== null && tabStrip.contains(event.target as Node));

addEventListener("dragover", (event) => {
  if (!event.dataTransfer?.types.includes("Files")) return;
  event.preventDefault();
  marksTabs(event);
});
addEventListener("dragleave", (event) => {
  if (!event.relatedTarget) marksTabs(null);
});
addEventListener("drop", (event) => {
  marksTabs(null);
  const files = [...(event.dataTransfer?.files ?? [])];
  if (!files.length) return;
  event.preventDefault();
  void (opens(event) ? openDropped(files) : placeFiles(files, { x: event.clientX, y: event.clientY })).catch(report);
});

new ResizeObserver(() => {
  // A smaller window must not leave the canvas outside it.
  look((view) => view);
  core.redraw();
}).observe(stage);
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

/** The engine, for an agent: unlike `call`, a failure reaches the one who asked. */
async function engine<T = void>(method: string, args: unknown[] = []): Promise<T> {
  const doc = current();
  if (!doc) throw new Error("no drawing is open");
  const result = await core.call<T>(method, [doc.id, ...args], doc.id);
  core.redraw();
  return result;
}

async function ready() {
  const doc = current();
  if (!doc) throw new Error("no drawing is open");
  editor?.finish();
  await needFonts(doc);
  return doc;
}

const openDialog = () => document.querySelector("dialog[open] h3")?.textContent ?? null;

function summary() {
  const doc = current();
  return {
    drawing: doc?.name ?? null,
    tool,
    selection: doc?.state?.selection ?? null,
    dialog: openDialog(),
    status: status.textContent,
  };
}

function base64(bytes: Uint8Array): string {
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(binary);
}

async function agentInspect(image: boolean) {
  const doc = current();
  if (!doc) return summary();
  await ready();
  const state = doc.state!;
  const scale = Math.min(1, 1200 / Math.max(state.width, state.height));
  return {
    ...summary(),
    width: state.width,
    height: state.height,
    page: state.page,
    pages: state.pages,
    frames: state.states,
    fill: state.fill,
    stroke: state.stroke,
    symbols: state.symbols,
    styles: state.styles,
    objects: doc.layers,
    tabs: tabs.items.map((d) => ({ name: d.name, unsaved: dirty(d) })),
    image: image
      ? base64(await engine<Uint8Array>("export", [JSON.stringify({ ...defaults(), format: "png" }), scale]))
      : undefined,
  };
}

async function agentCommand(command: Command) {
  await ready();
  await engine("command", [JSON.stringify(command)]);
  if (command.cmd === "setTool") setToolButton(String(command.tool));
}

async function agentPointer(args: Record<string, any>) {
  const doc = await ready();
  if (args.tool) {
    if (!TOOLS.some((x) => x.id === args.tool)) throw new Error(`there is no tool ${args.tool}`);
    if (LOCAL.has(args.tool)) throw new Error(`the ${args.tool} tool only changes what the person sees or picks a colour`);
    setTool(args.tool);
  }
  const points = args.points as [number, number][];
  const send = (phase: number, [x, y]: [number, number]) =>
    engine("pointer", [phase, x, y, args.shift === true, args.alt === true, locked(), doc.view.zoom]);
  if (args.double) return send(3, points[0]);
  await send(0, points[0]);
  for (const point of points.slice(1)) await send(1, point);
  await send(2, points[points.length - 1]);
}

async function agentTrace(args: Record<string, any>) {
  await ready();
  const picked = current()?.state?.selection;
  if (picked?.count !== 1 || !["image", "bitmap"].includes(picked.kind)) throw new Error("select one picture first");
  await engine("trace", [Number(args.colors ?? 8), args.gradients !== false, args.removeBackground === true]);
}

async function agentFile(args: Record<string, any>): Promise<string> {
  const path = String(args.path ?? "");
  const fileName = path.split(/[/\\]/).pop() ?? "";
  const scale = Number(args.scale ?? 1);
  if (args.action === "new") {
    await open(String(args.name ?? t("Untitled {number}", { number: untitled++ })), Number(args.width ?? 1920), Number(args.height ?? 1080), 0);
    return "made a new drawing";
  }
  if (args.action === "open") {
    const { doc, kind, warnings } = await openBytes(await Files.readFile(path), fileName);
    if (kind === "flare") {
      doc.path = path;
      tabNames();
    }
    return JSON.stringify({ opened: fileName, warnings });
  }
  const doc = await ready();
  switch (args.action) {
    case "save": {
      doc.path = path;
      doc.name = Files.baseName(fileName);
      if (!(await save(doc))) throw new Error(status.textContent || "could not save");
      return `saved ${path}`;
    }
    case "export": {
      const ending = fileName.split(".").pop()!.toLowerCase();
      const format = args.format ?? (ending === "jpeg" ? "jpg" : ending);
      const bytes = await engine<Uint8Array>("export", [JSON.stringify({ ...defaults(), format }), scale]);
      await Files.writeFile(path, bytes, false);
      return `exported ${path}`;
    }
    case "exportFolder": {
      const folder = { path, name: fileName };
      if (args.kind === "html") return `${await writePacked(folder, await engine<Uint8Array>("export_prototype", [scale]))} files`;
      if (args.kind === "table" || args.kind === "sprites") {
        return `${await writePacked(folder, await engine<Uint8Array>("export_web_slices", [args.kind, JSON.stringify(defaults()), scale]))} files`;
      }
      if (args.kind !== "slices") throw new Error("kind is html, table, sprites or slices");
      let count = 0;
      for (const [index, slice] of (doc.state?.slices ?? []).entries()) {
        if (slice.hotspot) continue;
        const chosen = slice.optimize ?? defaults();
        const bytes = await engine<Uint8Array>("export_slice", [index, JSON.stringify(chosen), scale]);
        await Files.writeInFolder(path, `${slice.name}.${extensionOf(chosen.format)}`, bytes);
        count++;
      }
      return `${count} slices`;
    }
    case "place": {
      const picture = await Files.readFile(path);
      if (args.slot && (await fillSlot(Number(args.slot), picture, Files.baseName(fileName)))) return `put ${fileName} in the placeholder`;
      await engine("place_image", [picture, Files.baseName(fileName)]);
      setTool("select");
      return `placed ${fileName}`;
    }
    case "text":
      await engine("place_text", [String(args.words ?? "")]);
      return "placed the words";
    case "close":
      if (dirty(doc)) throw new Error("it has changes that are not saved; save it first");
      await closeTab(doc.id);
      return "closed";
    default:
      throw new Error("there is no such file action");
  }
}

serveAgents({
  inspect: agentInspect,
  command: (command) => agentCommand(command as Command),
  pointer: agentPointer,
  menu: (id) => commands[id](),
  file: agentFile,
  trace: agentTrace,
  summary,
}).catch(report);

listen<string>("menu", (event) => commands[event.payload]?.()).catch(
  (error) => (status.textContent = t("Menus are not connected: {error}", { error: String(error) })),
);

setInterval(() => void autosave().catch(report), 15_000);

async function start() {
  translatePage(document);
  document.documentElement.lang = language();
  // Fonts first: a recovered drawing needs them to be drawn.
  // Loading it also gives text in a missing font something to be drawn with.
  await listFonts()
    .then(() => loadFont(core, (textFont = defaultFamily(families))))
    .catch(report);
  // Started with a file, as by "Open with". Recovery waits for an ordinary start, since
  // another copy of Flare may still be working on what it saved.
  const given = await Files.startupFiles().catch(() => []);
  void tidyDiscarded().catch(report);
  for (const file of given) await openPath(file);
  if (!given.length && !(await recover().catch(report))) await open(t("Untitled {number}", { number: untitled++ }), 1920, 1080, 0);
}
void start();
