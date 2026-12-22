// Where the canvas sits in the window. Lengths are in CSS pixels, so that moving the window
// between screens does not move the drawing:  screen = document * zoom + (x, y).

export type View = { zoom: number; x: number; y: number };
export type Size = { width: number; height: number };

export const MIN_ZOOM = 0.01;
export const MAX_ZOOM = 64;
const STEPS = [0.01, 0.02, 0.03, 0.06, 0.125, 0.25, 0.5, 2 / 3, 1, 1.5, 2, 3, 4, 8, 16, 32, 64];

const clampZoom = (zoom: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));

function centred(doc: Size, stage: Size, zoom: number): View {
  return { zoom, x: (stage.width - doc.width * zoom) / 2, y: (stage.height - doc.height * zoom) / 2 };
}

/** The whole canvas, centred, with a margin around it. */
export function fit(doc: Size, stage: Size, margin = 24): View {
  const room = (length: number) => Math.max(1, length - margin * 2);
  return centred(doc, stage, clampZoom(Math.min(room(stage.width) / doc.width, room(stage.height) / doc.height)));
}

/** Zooms so that the screen point (px, py) stays over the same part of the drawing. */
export function zoomTo(view: View, zoom: number, px: number, py: number): View {
  const next = clampZoom(zoom);
  const k = next / view.zoom;
  return { zoom: next, x: px - (px - view.x) * k, y: py - (py - view.y) * k };
}

export function pan(view: View, dx: number, dy: number): View {
  return { zoom: view.zoom, x: view.x + dx, y: view.y + dy };
}

/** The next fixed zoom level above (1) or below (-1). */
export function step(zoom: number, direction: 1 | -1): number {
  const slack = zoom * 0.001;
  const next =
    direction > 0 ? STEPS.find((s) => s > zoom + slack) : [...STEPS].reverse().find((s) => s < zoom - slack);
  return next ?? clampZoom(zoom);
}

export function percent(zoom: number): string {
  const value = zoom * 100;
  return `${value < 10 ? value.toFixed(1) : Math.round(value)}%`;
}
