// The panel that follows the selection.

import { convert, css, hex, parse, SWATCHES } from "./color";
import { button, check, h, number, select } from "./dom";
import type { Color, Command, Paint, State } from "./types";

type Run = (command: Command) => void;

function colorField(color: Color, apply: (color: Color) => void): HTMLElement {
  const picker = h("input", { type: "color", value: hex(color) });
  const text = h("input", { type: "text", value: hex(color), size: 8, className: "hex" });
  const alpha = h("input", {
    type: "number", min: "0", max: "100", title: "Opacity %",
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

function paintEditor(title: string, paint: Paint | null, apply: (paint: Paint | null) => void): HTMLElement {
  const kinds: [string, string][] = [
    ["none", "None"], ["solid", "Solid"], ["linear", "Linear"], ["radial", "Radial"],
  ];
  const box = h(
    "section",
    {},
    h(
      "div",
      { className: "row" },
      h("h3", {}, title),
      select(kinds, paint?.type ?? "none", (kind) => apply(convert(paint, kind as "none" | Paint["type"]))),
    ),
  );
  if (!paint) return box;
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
    if (stops.length > 2) row.append(button("×", "Remove color", () => apply({ ...paint, stops: stops.filter((_, j) => j !== i) })));
    box.append(row);
  });
  box.append(
    button("Add color", "Add a gradient color", () =>
      apply({ ...paint, stops: [...stops, { offset: 0.5, color: stops[0].color }] }),
    ),
  );
  return box;
}

const row = (...children: (Node | null | false)[]) => h("div", { className: "row" }, ...children);

export function properties(state: State, run: Run, fonts: string[]): Node[] {
  const out: Node[] = [];
  const s = state.selection;
  if (!s) {
    out.push(
      h(
        "section",
        {},
        h("h3", {}, "Canvas"),
        row(
          number("W", state.width, (width) => run({ cmd: "setCanvas", width, height: state.height })),
          number("H", state.height, (height) => run({ cmd: "setCanvas", width: state.width, height })),
        ),
        colorField(state.background, (color) => run({ cmd: "setBackground", color })),
        row(
          button("Trim", "Fit the canvas to what is on it", () => run({ cmd: "trimCanvas" })),
          button("Clear guides", "Remove all guides", () => run({ cmd: "clearGuides" })),
        ),
      ),
      h(
        "section",
        {},
        h("h3", {}, "Snapping"),
        check("Snap to guides and objects", state.snap, (snap) => run({ cmd: "setSettings", snap })),
        check("Show grid", state.showGrid, (showGrid) => run({ cmd: "setSettings", showGrid })),
        check("Snap to grid", state.snapGrid, (snapGrid) => run({ cmd: "setSettings", snapGrid })),
        number("Grid", state.grid, (grid) => run({ cmd: "setSettings", grid })),
      ),
    );
  } else {
    out.push(
      h(
        "section",
        {},
        h("h3", {}, s.count > 1 ? `${s.count} objects` : s.name || s.kind),
        row(number("X", s.x, (value) => run({ cmd: "setX", value })), number("Y", s.y, (value) => run({ cmd: "setY", value }))),
        row(
          number("W", s.width, (value) => run({ cmd: "setWidth", value })),
          number("H", s.height, (value) => run({ cmd: "setHeight", value })),
        ),
        row(
          s.count === 1 && number("Angle", s.angle, (value) => run({ cmd: "setAngle", value })),
          number("Opacity", s.opacity * 100, (v) => run({ cmd: "setOpacity", value: v / 100 })),
        ),
        row(
          s.radius !== null && number("Radius", s.radius, (value) => run({ cmd: "setRadius", value })),
          s.sides !== null && number("Sides", s.sides, (v) => run({ cmd: "setSides", value: Math.round(v) })),
          s.points !== null && number("Points", s.points, (v) => run({ cmd: "setPoints", value: Math.round(v) })),
          s.inner !== null && number("Inner %", s.inner * 100, (v) => run({ cmd: "setInner", value: v / 100 })),
        ),
        row(
          button("⇋", "Flip horizontally", () => run({ cmd: "flip", vertical: false })),
          button("⥯", "Flip vertically", () => run({ cmd: "flip", vertical: true })),
          button("↻", "Rotate 90°", () => run({ cmd: "rotate", degrees: 90 })),
          button("Front", "Bring to front", () => run({ cmd: "arrange", to: "front" })),
          button("Back", "Send to back", () => run({ cmd: "arrange", to: "back" })),
        ),
        row(
          ...(["left", "center", "right", "top", "middle", "bottom"] as const).map((to, i) =>
            button(["⇤", "↔", "⇥", "⤒", "↕", "⤓"][i], `Align ${to}`, () => run({ cmd: "align", to })),
          ),
        ),
        row(
          s.count > 2 && button("Space across", "Distribute horizontally", () => run({ cmd: "distribute", vertical: false })),
          s.count > 2 && button("Space down", "Distribute vertically", () => run({ cmd: "distribute", vertical: true })),
          s.count > 1 && button("Group", "Group (⌘G)", () => run({ cmd: "group" })),
          s.kind === "group" && button("Ungroup", "Ungroup (⇧⌘G)", () => run({ cmd: "ungroup" })),
        ),
      ),
    );
    if (s.text) out.push(textSection(s.text, run, fonts));
  }
  // With nothing selected these are the settings for the next object.
  if (!s || s.painted) {
    const fill = s ? s.fill : state.fill;
    const stroke = s ? s.stroke : state.stroke;
    const width = s ? s.strokeWidth : state.strokeWidth;
    out.push(paintEditor("Fill", fill, (paint) => run({ cmd: "setFill", paint })));
    const editor = paintEditor("Stroke", stroke, (paint) => run({ cmd: "setStroke", paint }));
    if (stroke) editor.append(number("Width", width, (value) => run({ cmd: "setStrokeWidth", value }), { min: "0" }));
    out.push(editor);
  }
  return out;
}

function textSection(text: NonNullable<NonNullable<State["selection"]>["text"]>, run: Run, fonts: string[]) {
  const set = (change: Record<string, unknown>) => run({ cmd: "setText", ...change });
  const families: [string, string][] = [...new Set([text.font, ...fonts])].map((f) => [f, f]);
  const weights: [string, string][] = [
    ["100", "Thin"], ["300", "Light"], ["400", "Regular"], ["500", "Medium"],
    ["600", "Semibold"], ["700", "Bold"], ["900", "Black"],
  ];
  return h(
    "section",
    {},
    h("h3", {}, "Text"),
    select(families, text.font, (font) => set({ font })),
    row(
      select(weights, String(text.weight), (w) => set({ weight: Number(w) })),
      check("Italic", text.italic, (italic) => set({ italic })),
    ),
    row(
      number("Size", text.size, (size) => set({ size }), { min: "1" }),
      number("Line", text.line_height, (lineHeight) => set({ lineHeight }), { step: "0.1" }),
      number("Spacing", text.spacing, (spacing) => set({ spacing })),
    ),
    row(
      ...(["left", "center", "right"] as const).map((align) => {
        const b = button(align[0].toUpperCase() + align.slice(1), `Align ${align}`, () => set({ align }));
        b.setAttribute("aria-pressed", String(text.align === align));
        return b;
      }),
    ),
  );
}
