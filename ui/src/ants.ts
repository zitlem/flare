// The moving dashed line around selected pixels. It is drawn over the canvas, so it can move
// without the drawing being rendered again.

import type { View } from "./view.ts";

/** The path data for lines of x, y, x, y in document coordinates, as they lie on screen. */
export function path(lines: number[][], view: View): string {
  return lines
    .map((line) => {
      let d = "";
      for (let i = 0; i + 1 < line.length; i += 2) {
        // Half a point over, so that a one-point line is sharp.
        const x = Math.round(line[i] * view.zoom + view.x) + 0.5;
        const y = Math.round(line[i + 1] * view.zoom + view.y) + 0.5;
        d += `${i ? "L" : "M"}${x} ${y}`;
      }
      return d;
    })
    .join("");
}
