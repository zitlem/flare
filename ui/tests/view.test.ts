import assert from "node:assert/strict";
import { test } from "node:test";
import { fit, keep, MAX_ZOOM, pan, percent, step, wheelZoom, zoomStep, zoomTo } from "../src/view.ts";

test("fit centres the canvas inside the margin", () => {
  assert.deepEqual(fit({ width: 100, height: 100 }, { width: 448, height: 248 }), { zoom: 2, x: 124, y: 24 });
});

test("zoom keeps the point under the pointer", () => {
  const before = { zoom: 2, x: 30, y: 40 };
  const after = zoomTo(before, 5, 100, 80);
  assert.equal((100 - after.x) / after.zoom, (100 - before.x) / before.zoom);
  assert.equal((80 - after.y) / after.zoom, (80 - before.y) / before.zoom);
});

test("zoom stays within its limits", () => {
  assert.equal(zoomTo({ zoom: 1, x: 0, y: 0 }, 1e9, 0, 0).zoom, MAX_ZOOM);
  assert.equal(step(MAX_ZOOM, 1), MAX_ZOOM);
});

test("steps go to the neighbouring level", () => {
  assert.equal(step(1, 1), 1.5);
  assert.equal(step(1, -1), 2 / 3);
  assert.equal(step(1.2, 1), 1.5);
  assert.equal(percent(2 / 3), "67%");
});

test("ruler steps are round and far enough apart", async () => {
  const { tick } = await import("../src/rulers.ts");
  assert.equal(tick(1), 100);
  assert.equal(tick(0.25), 500);
  assert.equal(tick(32), 2);
});

test("the canvas cannot be scrolled away", () => {
  const stage = { width: 1000, height: 800 };
  // Larger than the window: an edge comes no further in than the margin.
  const big = { width: 3000, height: 2000 };
  assert.deepEqual(keep(pan({ zoom: 1, x: 0, y: 0 }, 1e6, 1e6), big, stage), { zoom: 1, x: 100, y: 100 });
  assert.deepEqual(keep(pan({ zoom: 1, x: 0, y: 0 }, -1e6, -1e6), big, stage), { zoom: 1, x: -2100, y: -1300 });
  // Smaller than the window: it stays wholly in view, and a fitted one is left alone.
  const small = { width: 200, height: 100 };
  assert.deepEqual(keep({ zoom: 1, x: 5000, y: -5000 }, small, stage), { zoom: 1, x: 700, y: 100 });
  const fitted = fit(big, stage);
  assert.deepEqual(keep(fitted, big, stage), fitted);
});

test("selection lines follow the view", async () => {
  const { path } = await import("../src/ants.ts");
  assert.equal(path([[0, 0, 10, 0], [1, 1, 1, 2]], { zoom: 2, x: 5, y: 5 }), "M5.5 5.5L25.5 5.5M7.5 7.5L7.5 9.5");
  assert.equal(path([], { zoom: 1, x: 0, y: 0 }), "");
});

test("a wheel notch zooms by the chosen step, and a trackpad movement by less", () => {
  assert.ok(Math.abs(wheelZoom(-100, 10) - 1.1) < 1e-9);
  assert.ok(Math.abs(wheelZoom(120, 25) - 1 / 1.25) < 1e-9);
  assert.equal(wheelZoom(-2, 10), Math.exp(0.02));
  assert.equal(zoomStep(Number("")), 10);
  assert.equal(zoomStep(500), 100);
});
