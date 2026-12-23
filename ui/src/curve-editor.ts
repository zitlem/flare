// A curve from input (across) to output (up): drag points, click to add one, double-click to
// take one away.

import { h } from "./dom";

export type Points = [number, number][];

const svg = <K extends keyof SVGElementTagNameMap>(tag: K, attributes: Record<string, string | number>) => {
  const element = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, String(value));
  return element;
};

const clamp = (v: number) => Math.round(Math.min(255, Math.max(0, v)));

/** The points with one moved; it cannot pass its neighbours. */
export function move(points: Points, index: number, x: number, y: number): Points {
  const low = index > 0 ? points[index - 1][0] + 1 : 0;
  const high = index < points.length - 1 ? points[index + 1][0] - 1 : 255;
  return points.map((p, i) => (i === index ? [clamp(Math.min(high, Math.max(low, x))), clamp(y)] : p));
}

/** The points with one more, and its place among them. */
export function add(points: Points, x: number, y: number): [Points, number] {
  const at = points.findIndex((p) => p[0] >= x);
  const index = at < 0 ? points.length : at;
  if (points[index]?.[0] === clamp(x)) return [points, index];
  const next: Points = [...points.slice(0, index), [clamp(x), clamp(y)], ...points.slice(index)];
  return [next, index];
}

export function curveEditor(start: Points, apply: (points: Points) => void): HTMLElement {
  let points = start.length >= 2 ? [...start] : ([[0, 0], [255, 255]] as Points);
  let held: number | null = null;
  const box = svg("svg", { viewBox: "-6 -6 268 268", class: "curve" });
  const line = svg("polyline", { fill: "none", stroke: "currentColor", "stroke-width": 2 });
  const dots = svg("g", {});
  box.append(svg("rect", { x: 0, y: 0, width: 255, height: 255, fill: "none", stroke: "var(--line)" }), line, dots);
  const draw = () => {
    line.setAttribute("points", points.map(([x, y]) => `${x},${255 - y}`).join(" "));
    dots.replaceChildren(...points.map(([x, y]) => svg("circle", { cx: x, cy: 255 - y, r: 6, fill: "currentColor" })));
  };
  const where = (e: MouseEvent): [number, number] => {
    const area = box.getBoundingClientRect();
    const k = 268 / area.width;
    return [(e.clientX - area.left) * k - 6, 255 - ((e.clientY - area.top) * k - 6)];
  };
  const near = (x: number, y: number) => points.findIndex((p) => Math.hypot(p[0] - x, p[1] - y) < 12);
  box.addEventListener("pointerdown", (e) => {
    const [x, y] = where(e);
    held = near(x, y);
    if (held < 0) [points, held] = add(points, x, y);
    box.setPointerCapture(e.pointerId);
    draw();
  });
  box.addEventListener("pointermove", (e) => {
    if (held === null) return;
    points = move(points, held, ...where(e));
    draw();
  });
  box.addEventListener("pointerup", () => {
    if (held === null) return;
    held = null;
    apply(points);
  });
  box.addEventListener("dblclick", (e) => {
    const index = near(...where(e));
    if (index < 0 || points.length <= 2) return;
    points = points.filter((_, i) => i !== index);
    draw();
    apply(points);
  });
  draw();
  return h("div", {}, box as unknown as Node);
}
