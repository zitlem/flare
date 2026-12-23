import assert from "node:assert/strict";
import { test } from "node:test";
import { add, move } from "../src/curve-points.ts";

test("a curve point cannot pass its neighbours", () => {
  assert.deepEqual(move([[0, 0], [100, 100], [255, 255]], 1, 400, -20)[1], [254, 0]);
});

test("a new curve point goes in order", () => {
  const [points, index] = add([[0, 0], [255, 255]], 90.4, 200);
  assert.deepEqual([points[1], index], [[90, 200], 1]);
});
