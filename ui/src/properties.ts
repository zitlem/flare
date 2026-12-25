// The panel that follows the selection.

import { t } from "./i18n.ts";
import { word } from "./words.ts";
import { convert, css, hex, parse, SHAPES, SWATCHES } from "./color";
import { button, check, h, number, select } from "./dom";
import { AUTO_SHAPES } from "./auto-shapes";
import { BRUSHES } from "./brushes";
import { curveEditor } from "./curve-editor";
import { added, removed, tidySwatches } from "./swatch-list";
import { EFFECTS } from "./effects";
import { inUnit, pixelsPer, type Unit } from "./units";
import type { TextRange } from "./text-editor";
import type { TextSpec, Color, Command, Effect, Line, Paint, State } from "./types";

type Run = (command: Command) => void;

const LOCK = "flare.lockProportions";
export const locked = () => localStorage.getItem(LOCK) === "1";

function colorField(color: Color, apply: (color: Color) => void): HTMLElement {
  const picker = h("input", { type: "color", value: hex(color), title: t("Color") });
  const text = h("input", { type: "text", value: hex(color), title: t("Color code"), size: 8, className: "hex" });
  const alpha = h("input", {
    type: "number", min: "0", max: "100", title: t("Opacity %"),
    value: String(Math.round((color[3] / 255) * 100)), className: "alpha",
  });
  const a = () => Math.round((Math.min(100, Math.max(0, Number(alpha.value))) / 100) * 255);
  picker.addEventListener("change", () => apply(parse(picker.value, a())!));
  text.addEventListener("change", () => {
    const parsed = parse(text.value, a());
    if (parsed) apply(parsed);
    else text.value = hex(color);
  });
  alpha.addEventListener("change", () => apply([color[0], color[1], color[2], a()]));
  return h("div", { className: "color" }, picker, text, alpha, "%");
}

/** One press for no paint, shown as the checkerboard of see-through. */
function clear(paint: Paint | null, apply: (paint: Paint | null) => void): HTMLElement {
  const swatch = button("", t("Transparent"), () => apply(null));
  swatch.className = "clear-paint";
  swatch.setAttribute("aria-pressed", String(!paint));
  return swatch;
}

function paintEditor(
  title: string,
  paint: Paint | null,
  apply: (paint: Paint | null) => void,
  pattern?: () => void,
): HTMLElement {
  const kinds: [string, string][] = [
    ["none", t("Transparent")], ["solid", t("Solid")], ["linear", t("Linear")], ["radial", t("Radial")], ...SHAPES,
  ];
  const box = h(
    "section",
    {},
    h(
      "div",
      { className: "row" },
      h("h3", {}, title),
      clear(paint, apply),
      select(
        pattern ? [...kinds, ["pattern", t("Pattern…")]] : kinds,
        paint?.type === "shaped" ? paint.shape : (paint?.type ?? "none"),
        (kind) => (kind === "pattern" ? pattern!() : apply(convert(paint, kind))),
      ),
    ),
  );
  if (!paint) return box;
  if (paint.type === "pattern") {
    box.append(
      number(t("Tile %"), paint.scale * 100, (v) => apply({ ...paint, scale: Math.min(10000, Math.max(1, v)) / 100 })),
      button(t("Change picture…"), t("Choose another picture"), () => pattern?.()),
    );
    return box;
  }
  if (paint.type === "solid") {
    box.append(
      colorField(paint.color, (color) => apply({ type: "solid", color })),
      h(
        "div",
        { className: "swatches" },
        ...SWATCHES.map((s) => {
          const swatch = button("", s, () => apply({ type: "solid", color: parse(s, paint.color[3])! }));
          swatch.style.background = s;
          return swatch;
        }),
      ),
      savedSwatches(paint.color, (color) => apply({ type: "solid", color })),
    );
    return box;
  }
  const stops = paint.stops;
  const bar = h("div", { className: "gradient" });
  bar.style.background = `linear-gradient(to right, ${stops
    .map((s) => `${css(s.color)} ${s.offset * 100}%`)
    .join(", ")})`;
  box.append(bar);
  stops.forEach((stop, i) => {
    const change = (next: typeof stop) => apply({ ...paint, stops: stops.map((s, j) => (j === i ? next : s)) });
    const row = h(
      "div",
      { className: "row" },
      colorField(stop.color, (color) => change({ ...stop, color })),
      number("@", stop.offset * 100, (v) => change({ ...stop, offset: Math.min(1, Math.max(0, v / 100)) })),
    );
    if (stops.length > 2) row.append(button("×", t("Remove color"), () => apply({ ...paint, stops: stops.filter((_, j) => j !== i) })));
    box.append(row);
  });
  box.append(
    button(t("Add color"), t("Add a gradient color"), () =>
      apply({ ...paint, stops: [...stops, { offset: 0.5, color: stops[0].color }] }),
    ),
  );
  return box;
}

const SWATCH_STORE = "flare.swatches";

/** The person's own colors. The last button adds the current one; Option-click removes. */
function savedSwatches(current: Color, apply: (color: Color) => void): HTMLElement {
  const read = () => {
    try {
      return tidySwatches(JSON.parse(localStorage.getItem(SWATCH_STORE) ?? "[]"));
    } catch {
      return [];
    }
  };
  const box = h("div", { className: "swatches" });
  const write = (list: Color[]) => {
    localStorage.setItem(SWATCH_STORE, JSON.stringify(list));
    draw();
  };
  const draw = () => {
    box.replaceChildren(
      ...read().map((color) => {
        const swatch = h("button", { title: t("{color} · Option-click removes", { color: hex(color) }) });
        swatch.style.background = css(color);
        swatch.addEventListener("click", (e) => (e.altKey ? write(removed(read(), color)) : apply(color)));
        return swatch;
      }),
      button("+", t("Save the current color as a swatch"), () => write(added(read(), current))),
    );
  };
  draw();
  return box;
}

const row = (...children: (Node | null | false)[]) => h("div", { className: "row" }, ...children);

export function properties(
  state: State,
  run: Run,
  fonts: string[],
  pattern: () => void,
  picked: TextRange | null = null,
  unit: Unit,
  sizes: { imageSize: () => void; canvasSize: () => void; pageGrid: () => void },
  hose: () => void = () => {},
): Node[] {
  /** A number box for a length, shown and typed in the chosen unit. */
  const length = (label: string, pixels: number, apply: (pixels: number) => void) => {
    const field = number(label, 0, (v) => apply(v * pixelsPer(unit, state.ppi)));
    field.querySelector("input")!.value = String(inUnit(pixels, unit, state.ppi));
    return field;
  };
  const out: Node[] = [];
  const s = state.selection;
  if (state.tool === "slice" || state.slices.length) out.push(sliceList(state, run));
  if (["paint", "eraser", "clone", "retouch", "bucket", "marquee", "lasso", "wand", "ovalMarquee", "polygonLasso"].includes(state.tool)) out.push(paintOptions(state, run));
  if (state.tool === "brush" && !s) {
    out.push(
      h(
        "section",
        {},
        h("h3", {}, t("Brush")),
        brushSelect((brush) => run({ cmd: "setStrokeStyle", brush })),
        button(t("Image hose from a picture…"), t("Stamp your own picture along brush strokes"), hose),
        number(t("Soft edge %"), state.brushSoft * 100, (v) => run({ cmd: "setStrokeStyle", soft: v / 100 }), { min: "0", max: "100" }),
      ),
    );
  }
  if (state.tool === "autoShape") {
    out.push(
      h(
        "section",
        {},
        h("h3", {}, t("Auto Shape")),
        select(AUTO_SHAPES.map(([id, name]) => [id, name]), state.autoShape, (autoShape) => run({ cmd: "setSettings", autoShape })),
      ),
    );
  }
  // Before anything is drawn; a selected polygon or star has its own box above.
  if (state.tool === "polygon" && s?.sides == null) {
    out.push(h("section", {}, h("h3", {}, t("Polygon")), number(t("Sides"), state.nextSides, (v) => run({ cmd: "setSides", value: Math.round(v) }))));
  }
  if (state.tool === "star" && s?.points == null) {
    out.push(h("section", {}, h("h3", {}, t("Star")), number(t("Points"), state.nextPoints, (v) => run({ cmd: "setPoints", value: Math.round(v) }))));
  }
  if (s?.auto) out.push(autoSection(s.auto, run));
  if (s?.button) out.push(buttonSection(s.button, state.pages, run));
  if (state.tool === "reshape") out.push(reshapeOptions(state, run));
  if (!s) {
    out.push(
      h(
        "section",
        {},
        h("h3", {}, t("Canvas")),
        h("p", { className: "size" }, `${inUnit(state.width, unit, state.ppi)} × ${inUnit(state.height, unit, state.ppi)} ${unit}`),
        row(
          button(t("Image size…"), t("Make the whole drawing larger or smaller"), sizes.imageSize),
          button(t("Canvas size…"), t("Add or take away room around the drawing"), sizes.canvasSize),
        ),
        // A colour picked for a see-through canvas fills it.
        colorField(state.background, (color) => {
          const [r, g, b, a] = color;
          const filled = !state.background[3] && !a ? 255 : a;
          run({ cmd: "setBackground", color: [r, g, b, filled] });
        }),
        check(t("Transparent background"), !state.background[3], (clear) => {
          const [r, g, b] = state.background;
          run({ cmd: "setBackground", color: [r, g, b, clear ? 0 : 255] });
        }),
        row(
          button(t("Fit canvas"), t("Fit the canvas to what is on it"), () => run({ cmd: "trimCanvas" })),
          button(t("Clear guides"), t("Remove all guides"), () => run({ cmd: "clearGuides" })),
        ),
        row(button(t("Page grid…"), t("Divide the page into columns and rows"), sizes.pageGrid)),
      ),
      h(
        "section",
        {},
        h("h3", {}, t("Snapping")),
        check(t("Snap to guides and objects"), state.snap, (snap) => run({ cmd: "setSettings", snap })),
        check(t("Show grid"), state.showGrid, (showGrid) => run({ cmd: "setSettings", showGrid })),
        check(t("Snap to grid"), state.snapGrid, (snapGrid) => run({ cmd: "setSettings", snapGrid })),
        number(t("Grid"), state.grid, (grid) => run({ cmd: "setSettings", grid })),
      ),
    );
  } else {
    out.push(
      h(
        "section",
        {},
        h("h3", { "data-key": "object" }, s.count > 1 ? t("{count} objects", { count: s.count }) : s.name || word(s.kind)),
        row(length("X", s.x, (value) => run({ cmd: "setX", value })), length("Y", s.y, (value) => run({ cmd: "setY", value }))),
        row(
          length("W", s.width, (value) =>
            run(locked() && s.width > 0 ? { cmd: "setSize", width: value, height: (s.height * value) / s.width } : { cmd: "setWidth", value })),
          length("H", s.height, (value) =>
            run(locked() && s.height > 0 ? { cmd: "setSize", width: (s.width * value) / s.height, height: value } : { cmd: "setHeight", value })),
        ),
        check(t("Lock proportions"), locked(), (keep) => localStorage.setItem(LOCK, keep ? "1" : "")),
        row(
          s.count === 1 && number(t("Angle"), s.angle, (value) => run({ cmd: "setAngle", value })),
          number(t("Opacity"), s.opacity * 100, (v) => run({ cmd: "setOpacity", value: v / 100 })),
        ),
        row(
          s.radius !== null && number(t("Radius"), s.radius, (value) => run({ cmd: "setRadius", value })),
          s.sides !== null && number(t("Sides"), s.sides, (v) => run({ cmd: "setSides", value: Math.round(v) })),
          s.points !== null && number(t("Points"), s.points, (v) => run({ cmd: "setPoints", value: Math.round(v) })),
          s.inner !== null && number(t("Inner %"), s.inner * 100, (v) => run({ cmd: "setInner", value: v / 100 })),
        ),
        row(
          button("⇋", t("Flip horizontally"), () => run({ cmd: "flip", vertical: false })),
          button("⥯", t("Flip vertically"), () => run({ cmd: "flip", vertical: true })),
          button("↻", t("Rotate 90°"), () => run({ cmd: "rotate", degrees: 90 })),
          button(t("Front"), t("Bring to front"), () => run({ cmd: "arrange", to: "front" })),
          button(t("Back"), t("Send to back"), () => run({ cmd: "arrange", to: "back" })),
        ),
        row(
          number(t("Skew X°"), 0, (x) => run({ cmd: "skew", x, y: 0 })),
          number(t("Skew Y°"), 0, (y) => run({ cmd: "skew", x: 0, y })),
        ),
        row(
          ...(["left", "center", "right", "top", "middle", "bottom"] as const).map((to, i) =>
            button(["⇤", "↔", "⇥", "⤒", "↕", "⤓"][i], t("Align {to}", { to: word(to) }), () => run({ cmd: "align", to })),
          ),
        ),
        s.count > 1 && row(
          button(t("Space evenly"), t("Share the page out among the selected items"), () => run({ cmd: "spaceEvenly", direction: null })),
        ),
        row(
          s.count > 2 && button(t("Space across"), t("Distribute horizontally"), () => run({ cmd: "distribute", vertical: false })),
          s.count > 2 && button(t("Space down"), t("Distribute vertically"), () => run({ cmd: "distribute", vertical: true })),
          s.count > 1 && button(t("Group"), t("Group (⌘G)"), () => run({ cmd: "group" })),
          s.kind === "path" && button(t("Join"), t("Join open paths, or close one"), () => run({ cmd: "join" })),
          (s.kind === "group" || s.kind === "combined") &&
            button(s.kind === "group" ? t("Ungroup") : t("Split"), t("Release the originals (⇧⌘G)"), () => run({ cmd: "ungroup" })),
        ),
        row(
          ...(s.count > 1
            ? (["union", "subtract", "intersect", "exclude"] as const).map((op) =>
                button(word(op), t("Combine: {op}", { op: word(op) }), () => run({ cmd: "combine", op })),
              )
            : []),
        ),
      ),
    );
    if (s.text) out.push(textSection(s.text, run, fonts));
    if (s.text && s.count === 1 && picked?.text === s.text.text) out.push(rangeSection(s.text, picked, run, fonts));
    if (s.nine) out.push(nineSlice(s.nine, run));
  }
  // With nothing selected these are the settings for the next object.
  if (!s || s.painted) {
    const fill = s ? s.fill : state.fill;
    const stroke = s ? s.stroke : state.stroke;
    const width = s ? s.strokeWidth : state.strokeWidth;
    out.push(paintEditor(t("Fill"), fill, (paint) => run({ cmd: "setFill", paint }), s ? pattern : undefined));
    const editor = paintEditor(t("Stroke"), stroke, (paint) => run({ cmd: "setStroke", paint }));
    if (stroke) editor.append(number(t("Width"), width, (value) => run({ cmd: "setStrokeWidth", value }), { min: "0" }));
    if (stroke && s?.line) editor.append(...lineStyle(s.line, run));
    out.push(editor);
  }
  if (s && s.count === 1) out.push(maskSection(s.hasMask, s.paintingMask, run));
  if (s) out.push(appearance(s.blend, s.effects, run), savedStyles(state, s.styleId, run));
  return out;
}

function maskSection(has: boolean, painting: boolean, run: Run): HTMLElement {
  if (!has) {
    return h("section", {}, h("h3", {}, t("Mask")), row(button(t("Add bitmap mask"), t("Hide parts by painting"), () => run({ cmd: "addMask" }))));
  }
  return h(
    "section",
    {},
    h("h3", {}, t("Mask")),
    row(
      check(t("Paint on mask"), painting, (on) => run({ cmd: "editMask", on })),
      button(t("Remove"), t("Remove the mask"), () => run({ cmd: "removeMask" })),
    ),
    ...(painting ? [h("p", { className: "hint" }, t("Eraser hides, Paint Brush brings back."))] : []),
  );
}

const WEIGHTS: [string, string][] = [
  ["100", t("Thin")], ["300", t("Light")], ["400", t("Regular")], ["500", t("Medium")],
  ["600", t("Semibold")], ["700", t("Bold")], ["900", t("Black")],
];

/** Controls for only the characters that were selected while typing. */
function rangeSection(text: TextSpec, range: TextRange, run: Run, fonts: string[]): HTMLElement {
  const set = (change: Record<string, unknown>) =>
    run({ cmd: "setTextRun", start: range.start, end: range.end, ...change });
  const families: [string, string][] = [["", t("Font…")], ...fonts.map((f) => [f, f] as [string, string])];
  const chosen = [...text.text].slice(range.start, range.end).join("");
  return h(
    "section",
    {},
    h("h3", {}, t("Only “{words}”", { words: chosen.length > 24 ? `${chosen.slice(0, 24)}…` : chosen })),
    select(families, "", (font) => font && set({ font })),
    row(
      select([["", t("Weight…")], ...WEIGHTS], "", (w) => w && set({ weight: Number(w) })),
      check(t("Italic"), text.italic, (italic) => set({ italic })),
      check(t("Underline"), text.underline, (underline) => set({ underline })),
    ),
    row(
      number(t("Size"), text.size, (size) => set({ size }), { min: "1" }),
      number(t("Kern px"), 0, (kern) => set({ kern })),
    ),
    colorField([0, 0, 0, 255], (color) => set({ color })),
    row(button(t("Same as the rest"), t("Remove these characters' own style"), () => set({ clear: true }))),
  );
}

function textSection(text: TextSpec, run: Run, fonts: string[]) {
  const set = (change: Record<string, unknown>) => run({ cmd: "setText", ...change });
  const families: [string, string][] = [...new Set([text.font, ...fonts])].map((f) => [f, f]);
  return h(
    "section",
    {},
    h("h3", {}, t("Text")),
    select(families, text.font, (font) => set({ font })),
    fonts.length > 0 && !fonts.includes(text.font) &&
      h("p", { className: "warning" }, t("{font} is not installed. Another font is shown.", { font: text.font })),
    row(
      select(WEIGHTS, String(text.weight), (w) => set({ weight: Number(w) })),
      check(t("Italic"), text.italic, (italic) => set({ italic })),
      check(t("Underline"), text.underline, (underline) => set({ underline })),
    ),
    row(
      number(t("Size"), text.size, (size) => set({ size }), { min: "1" }),
      number(t("Line"), text.line_height, (lineHeight) => set({ lineHeight }), { step: "0.1" }),
      number(t("Spacing"), text.spacing, (spacing) => set({ spacing })),
    ),
    row(
      number(t("Leading px"), text.options.leading ?? 0, (leading) => set({ leading }), { min: "0", title: t("0 follows Line") }),
      check(t("Auto kern"), !text.options.noKerning, (kerning) => set({ kerning })),
    ),
    row(
      select(
        [["off", t("Horizontal")], ["rightToLeft", t("Vertical, right to left")], ["leftToRight", t("Vertical, left to right")]],
        text.options.vertical,
        (vertical) => set({ vertical }),
      ),
      select(
        [["smooth", t("Smooth edges")], ["crisp", t("Crisp")], ["strong", t("Strong")], ["none", t("No anti-alias")]],
        text.options.smoothing,
        (smoothing) => set({ smoothing }),
      ),
    ),
    row(
      ...(["left", "center", "right", "justify"] as const).map((align) => {
        const b = button(word(align), t("Align {to}", { to: word(align) }), () => set({ align }));
        b.setAttribute("aria-pressed", String(text.align === align));
        return b;
      }),
    ),
  );
}

/** Where the selected button leads. Its Up, Over and Down looks are the symbol's three states. */
function buttonSection(button: { link: string; alt: string; target: string }, pages: string[], run: Run): HTMLElement {
  const text = (key: "link" | "alt" | "target", placeholder: string) => {
    const input = h("input", { type: "text", value: button[key], placeholder });
    input.addEventListener("change", () => run({ cmd: "setButton", [key]: input.value }));
    return input;
  };
  const link = text("link", t("Link: page name or https://…"));
  link.setAttribute("list", "button-pages");
  return h(
    "section",
    {},
    h("h3", {}, t("Button")),
    link,
    text("alt", t("Alternate text")),
    text("target", t("Target, e.g. _blank")),
    h("datalist", { id: "button-pages" }, ...pages.map((p) => h("option", { value: p.replace(/^◇ | ★$/g, "") }))),
    h("p", { className: "hint" }, t("Double-click the button to edit its states: 1 Up, 2 Over, 3 Down.")),
  );
}

/** The kind and the handle settings of the selected Auto Shape. */
function autoSection([kind, values]: [string, number[]], run: Run): HTMLElement {
  const fields = AUTO_SHAPES.find(([id]) => id === kind)?.[2] ?? [];
  return h(
    "section",
    {},
    h("h3", {}, t("Auto Shape")),
    select(AUTO_SHAPES.map(([id, name]) => [id, name]), kind, (shape) => run({ cmd: "setAuto", shape })),
    ...fields.map(([label, scale], index) =>
      number(label, values[index] * scale, (v) => run({ cmd: "setAuto", index, value: v / scale })),
    ),
  );
}

/** Brush presets under their Fireworks categories. */
function brushSelect(apply: (brush: string) => void): HTMLElement {
  const element = h(
    "select",
    {},
    h("option", { value: "?", textContent: t("Brush preset…") }),
    h("option", { value: "", textContent: t("Plain line") }),
    ...BRUSHES.map(([category, names]) =>
      h("optgroup", { label: t(category) }, ...names.map((n) => h("option", { value: `${category}/${n}`, textContent: t(n) }))),
    ),
  );
  element.addEventListener("change", () => element.value !== "?" && apply(element.value));
  return element;
}

function lineStyle(line: Line, run: Run): Node[] {
  const set = (change: Record<string, unknown>) => run({ cmd: "setStrokeStyle", ...change });
  const pattern = !line.dash ? "solid" : line.dash[0] === 0 ? "dotted" : "dashed";
  const options = (values: string[]): [string, string][] => values.map((v) => [v, word(v)]);
  return [
    row(
      select(options(["solid", "dashed", "dotted"]), pattern, (p) => set({ pattern: p })),
      select(options(["round", "butt", "square"]), line.cap, (cap) => set({ cap })),
      select(options(["round", "miter", "bevel"]), line.join, (join) => set({ join })),
    ),
    row(
      check(t("Start arrow"), line.start_arrow, (startArrow) => set({ startArrow })),
      check(t("End arrow"), line.end_arrow, (endArrow) => set({ endArrow })),
    ),
    row(
      select(
        [["center", t("Centred")], ["inside", t("Inside")], ["outside", t("Outside")]],
        line.align,
        (align) => set({ align }),
      ),
    ),
    row(
      select(options(["none", ...TEXTURES]), line.texture?.kind ?? "none", (texture) => set({ texture })),
      line.texture && number(t("Grain %"), line.texture.amount * 100, (v) => set({ amount: v / 100 })),
    ),
    row(number(t("Soft edge %"), line.soft * 100, (v) => set({ soft: v / 100 }), { min: "0", max: "100" })),
    brushSelect((brush) => set({ brush })),
  ];
}

const TEXTURES = [
  "grain", "chalk", "canvas", "paper", "linen", "sand", "brick", "dots", "stripes", "crosshatch", "mesh", "wood",
];

const BLENDS = [
  "normal", "multiply", "screen", "overlay", "darken", "lighten", "colorDodge", "colorBurn",
  "hardLight", "softLight", "difference", "exclusion", "hue", "saturation", "color", "luminosity",
  "average", "additive", "subtractive", "negation", "invert", "erase",
];

/** The settings of one effect. */
function effectFields(effect: Effect, change: (part: object) => void): Node[] {
  const values = effect as unknown as Record<string, unknown>;
  const out: Node[] = [];
  const fields = EFFECTS[effect.type].fields.map((f) => {
    if ("check" in f) return check(f.label, values[f.key] as boolean, (v) => change({ [f.key]: v }));
    const scale = f.scale ?? 1;
    return number(f.label, (values[f.key] as number) * scale, (v) => change({ [f.key]: v / scale }));
  });
  for (let i = 0; i < fields.length; i += 3) out.push(row(...fields.slice(i, i + 3)));
  if (effect.type === "levels") {
    for (const channel of ["rgb", "red", "green", "blue"] as const) {
      const tones = effect[channel];
      const set = (label: string, key: keyof typeof tones) => number(label, tones[key], (v) => change({ [channel]: { ...tones, [key]: v } }));
      out.push(
        h("h3", {}, word(channel)),
        row(set(t("Black"), "low"), set(t("Gamma"), "gamma"), set(t("White"), "high")),
        row(set(t("Out from"), "outLow"), set("to", "outHigh")),
      );
    }
  }
  if (effect.type === "curves") {
    for (const channel of ["rgb", "red", "green", "blue"] as const) {
      out.push(h("h3", {}, word(channel)));
      out.push(curveEditor(effect[channel], (points) => change({ [channel]: points })));
    }
  }
  if (effect.type === "outline") {
    const positions: [string, string][] = [["outside", t("Outside")], ["center", t("Centred")], ["inside", t("Inside")]];
    out.push(row(select(positions, effect.position, (position) => change({ position }))));
  }
  if (effect.type === "patternOverlay") {
    const textures: [string, string][] = TEXTURES.map((v) => [v, word(v)]);
    out.push(row(select(textures, effect.texture, (texture) => change({ texture }))));
  }
  if (effect.type === "gradientOverlay") {
    out.push(colorField(effect.from, (from) => change({ from })), colorField(effect.to, (to) => change({ to })));
  }
  if (effect.type === "colorFill" || effect.type === "gradientOverlay") {
    const modes = ["normal", "multiply", "screen", "overlay", "darken", "lighten", "difference", "additive"];
    out.push(row(select(modes.map((m) => [m, word(m)]), effect.blend, (blend) => change({ blend }))));
  }
  if ("color" in effect && typeof effect.color !== "boolean") {
    out.push(colorField(effect.color, (color) => change({ color })));
  }
  return out;
}

/** Blend mode and the list of live effects. */
function appearance(blend: string, effects: Effect[], run: Run): HTMLElement {
    const all = (next: Effect[]) => run({ cmd: "setEffects", effects: next });
  const box = h(
    "section",
    {},
    h("div", { className: "row" }, h("h3", {}, t("Effects")), select(
      [["", t("Add…")], ...Object.entries(EFFECTS).map(([k, e]) => [k, e.label] as [string, string])],
      "",
      (kind) => kind && all([...effects, EFFECTS[kind as Effect["type"]].start()]),
    )),
  );
  effects.forEach((effect, i) => {
    const change = (part: object) => all(effects.map((e, j) => (j === i ? ({ ...e, ...part } as Effect) : e)));
    box.append(
      row(h("h3", {}, EFFECTS[effect.type].label), button("×", t("Remove effect"), () => all(effects.filter((_, j) => j !== i)))),
      ...effectFields(effect, change),
    );
  });
  box.append(row(select(BLENDS.map((b) => [b, t("Blend: {mode}", { mode: word(b) })]), blend, (b) => run({ cmd: "setBlend", blend: b }))));
  return box;
}

/** Looks saved under names: choose one to apply, or save and redefine from the selection. */
function savedStyles(state: State, linked: number | null, run: Run): HTMLElement {
  const name = h("input", { type: "text", placeholder: t("New style name") });
  const save = () => name.value.trim() && run({ cmd: "saveStyle", name: name.value.trim() });
  name.addEventListener("keydown", (e) => e.key === "Enter" && save());
  return h(
    "section",
    {},
    h("h3", {}, t("Saved style")),
    state.styles.length > 0 &&
      select(
        [["", t("None")], ...state.styles.map(([id, label]) => [String(id), label] as [string, string])],
        String(linked ?? ""),
        (id) => id && run({ cmd: "applyStyle", id: Number(id) }),
      ),
    linked !== null &&
      row(
        button(t("Update style"), t("Give every object using it this look"), () => run({ cmd: "redefineStyle", id: linked })),
        button(t("Delete style"), t("Objects keep their look"), () => run({ cmd: "deleteStyle", id: linked })),
      ),
    row(name, button(t("Save"), t("Save this look as a style"), save)),
  );
}

function reshapeOptions(state: State, run: Run): HTMLElement {
  return h(
    "section",
    {},
    h("h3", {}, t("Reshape")),
    row(number(t("Size"), state.reshapeSize, (reshape) => run({ cmd: "setPaint", reshape }), { min: "4" })),
  );
}

function paintOptions(state: State, run: Run): HTMLElement {
  const set = (change: Record<string, unknown>) => run({ cmd: "setPaint", ...change });
  return h(
    "section",
    {},
    h("h3", {}, t("Bitmap")),
    row(
      number(t("Size"), state.brushSize, (size) => set({ size }), { min: "1" }),
      number(t("Hard %"), state.hardness * 100, (v) => set({ hardness: v / 100 })),
    ),
    state.tool === "clone" && row(check(t("Heal: keep the colors around"), state.heal, (heal) => set({ heal }))),
    state.tool === "clone" && h("p", { className: "hint" }, t("Option-click picks where to copy from.")),
    state.tool === "retouch" &&
      row(
        select(
          [["dodge", t("Dodge (lighten)")], ["burn", t("Burn (darken)")], ["sharpen", t("Sharpen")], ["blur", t("Blur")]],
          state.retouch,
          (retouch) => set({ retouch }),
        ),
        number(t("Strength %"), state.strength * 100, (v) => set({ strength: v / 100 })),
      ),
    row(number(t("Tolerance"), state.tolerance, (v) => set({ tolerance: Math.round(Math.min(255, Math.max(0, v))) }))),
    state.pixelSelection &&
      row(
        number(t("Feather"), 0, (radius) => run({ cmd: "feather", radius })),
        button(t("Deselect pixels"), t("Esc"), () => run({ cmd: "clearPixelSelection" })),
      ),
  );
}

function nineSlice(nine: [number, number, number, number], run: Run): HTMLElement {
  const [left, top, right, bottom] = nine;
  const set = (change: Partial<Record<"left" | "top" | "right" | "bottom", number>>) =>
    run({ cmd: "setNine", left, top, right, bottom, ...change });
  return h(
    "section",
    {},
    h("h3", {}, t("Nine-slice borders")),
    row(number("L", left, (v) => set({ left: v })), number("T", top, (v) => set({ top: v }))),
    row(number("R", right, (v) => set({ right: v })), number("B", bottom, (v) => set({ bottom: v }))),
  );
}

function sliceList(state: State, run: Run): HTMLElement {
  const box = h("section", {}, h("h3", {}, t("Slices")));
  if (!state.slices.length) box.append(h("span", {}, t("Drag on the canvas to make one.")));
  state.slices.forEach(({ name, width, height, link, alt, target: opens, hotspot, over }, index) => {
    const field = h("input", { type: "text", value: name, title: t("Name"), size: 10 });
    field.addEventListener("change", () => run({ cmd: "renameSlice", index, name: field.value.trim() }));
    box.append(row(field, h("span", {}, `${width}×${height}`), button("×", t("Delete"), () => run({ cmd: "deleteSlice", index }))));
    const text = (value: string, placeholder: string, key: "link" | "alt" | "target") => {
      const input = h("input", { type: "text", value, placeholder });
      input.addEventListener("change", () => run({ cmd: "linkSlice", index, [key]: input.value }));
      return input;
    };
    // Page names are offered; any web address can be typed.
    const to = text(link, t("Link: page name or https://…"), "link");
    to.setAttribute("list", "page-names");
    box.append(
      row(to),
      row(text(alt, t("Alternate text"), "alt"), text(opens, t("Target, e.g. _blank"), "target")),
      row(
        check(t("Hotspot (no cut)"), hotspot, (value) => run({ cmd: "linkSlice", index, hotspot: value })),
        number(t("Rollover state"), (over ?? -1) + 1, (v) => run({ cmd: "linkSlice", index, over: v >= 1 ? Math.round(v) - 1 : -1 }), {
          min: "0",
          title: t("The state shown under the pointer in HTML export; 0 for none"),
        }),
      ),
    );
  });
  const names = state.pages.map((p) => h("option", { value: p.replace(/^◇ | ★$/g, "") }));
  box.append(h("datalist", { id: "page-names" }, ...names));
  return box;
}
