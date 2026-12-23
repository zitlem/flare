// Rulers along the top and left of the canvas. Dragging from one makes a guide.

import type { View } from "./view.ts";

export const RULER = 18;

/** A round step, in ruler units, that puts labels at least 60 screen points apart. */
export function tick(zoom: number): number {
  const wanted = 60 / zoom;
  const power = 10 ** Math.floor(Math.log10(wanted));
  return [1, 2, 5, 10].map((m) => m * power).find((s) => s >= wanted)!;
}

export function drawRuler(canvas: HTMLCanvasElement, vertical: boolean, view: View | null, per = 1) {
  const ratio = devicePixelRatio;
  const length = vertical ? canvas.clientHeight : canvas.clientWidth;
  const width = Math.round((vertical ? RULER : length) * ratio);
  const height = Math.round((vertical ? length : RULER) * ratio);
  if (canvas.width !== width) canvas.width = width;
  if (canvas.height !== height) canvas.height = height;
  const c = canvas.getContext("2d")!;
  c.setTransform(ratio, 0, 0, ratio, 0, 0);
  c.clearRect(0, 0, canvas.clientWidth, canvas.clientHeight);
  if (!view) return;
  const style = getComputedStyle(canvas);
  c.fillStyle = c.strokeStyle = style.color;
  c.font = "9px system-ui";
  c.textBaseline = "top";
  const offset = vertical ? view.y : view.x;
  // Screen points to one unit, which is `per` document pixels.
  const zoom = view.zoom * per;
  const step = tick(zoom);
  const first = Math.floor(-offset / zoom / step) * step;
  c.beginPath();
  for (let at = first; at * zoom + offset < length; at += step) {
    for (let i = 0; i < 10; i++) {
      const p = Math.round((at + (step * i) / 10) * zoom + offset) + 0.5;
      const size = i === 0 ? RULER : i === 5 ? 7 : 4;
      c.moveTo(...((vertical ? [RULER, p] : [p, RULER]) as [number, number]));
      c.lineTo(...((vertical ? [RULER - size, p] : [p, RULER - size]) as [number, number]));
    }
    const label = String(Math.round(at * 10_000) / 10_000);
    const p = at * zoom + offset + 2;
    if (vertical) {
      c.save();
      c.translate(1, p);
      c.rotate(-Math.PI / 2);
      c.textAlign = "right";
      c.fillText(label, -4, 0);
      c.restore();
    } else {
      c.fillText(label, p, 1);
    }
  }
  c.lineWidth = 0.5;
  c.stroke();
}
