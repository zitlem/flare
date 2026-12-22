import type { Color, Paint } from "./types";

const two = (v: number) => v.toString(16).padStart(2, "0");

export const hex = (c: Color) => `#${two(c[0])}${two(c[1])}${two(c[2])}`;
export const css = (c: Color) => `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${c[3] / 255})`;

/** Reads "#rgb", "#rrggbb" or "#rrggbbaa", with or without the "#". */
export function parse(text: string, alpha = 255): Color | null {
  let s = text.trim().replace(/^#/, "");
  if (s.length === 3) s = [...s].map((c) => c + c).join("");
  if (!/^([0-9a-f]{6}|[0-9a-f]{8})$/i.test(s)) return null;
  const at = (i: number) => parseInt(s.slice(i, i + 2), 16);
  return [at(0), at(2), at(4), s.length === 8 ? at(6) : alpha];
}

export const firstColor = (paint: Paint): Color =>
  paint.type === "solid" ? paint.color
  : paint.type === "pattern" ? [74, 144, 226, 255]
  : (paint.stops[0]?.color ?? [0, 0, 0, 255]);

/** The same colors as another kind of paint. */
export function convert(paint: Paint | null, type: "none" | "solid" | "linear" | "radial"): Paint | null {
  if (type === "none") return null;
  const color = paint ? firstColor(paint) : ([74, 144, 226, 255] as Color);
  if (type === "solid") return { type, color };
  const stops =
    paint && (paint.type === "linear" || paint.type === "radial")
      ? paint.stops
      : [
          { offset: 0, color },
          { offset: 1, color: [255, 255, 255, color[3]] as Color },
        ];
  return type === "linear"
    ? { type, from: { x: 0, y: 0.5 }, to: { x: 1, y: 0.5 }, stops }
    : { type, from: { x: 0.5, y: 0.5 }, to: { x: 1, y: 0.5 }, stops };
}

export const SWATCHES = [
  "#000000", "#444444", "#888888", "#cccccc", "#ffffff", "#e5484d", "#f76b15", "#ffc53d",
  "#46a758", "#12a594", "#0090ff", "#3e63dd", "#8e4ec6", "#d6409f", "#a18072", "#4a90e2",
];
