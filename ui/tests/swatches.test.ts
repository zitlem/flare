import assert from "node:assert/strict";
import { test } from "node:test";
import { move, tidy } from "../src/panel-order.ts";
import { added, removed, tidySwatches } from "../src/swatch-list.ts";

test("saved swatches are kept once and survive bad storage", () => {
  const red: [number, number, number, number] = [255, 0, 0, 255];
  assert.deepEqual(added(added([], red), [...red]), [red]);
  assert.deepEqual(removed([red], [...red]), []);
  assert.deepEqual(tidySwatches([red, [1, 2], "x", [0, 0, 0, 999]]), [red]);
  assert.deepEqual(tidySwatches({ a: 1 }), []);
});

test("a floating panel keeps its place inside the window", () => {
  const a = tidy({ floating: { history: [1, 2], "history-box": { x: -50, y: 40 } } as never });
  assert.deepEqual(a.floating, { "history-box": { x: 0, y: 40 } });
  assert.deepEqual(move(a.order, "history-box", 0)[0], "history-box");
});
