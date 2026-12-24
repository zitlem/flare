import assert from "node:assert/strict";
import { test } from "node:test";
import { matching } from "../src/help.ts";

test("the search finds by any words, the best start first", () => {
  const entries = [
    { name: "Flip Vertical", where: "Modify" },
    { name: "Canvas Size…", where: "Canvas" },
    { name: "Rotate Canvas 90° Clockwise", where: "Canvas" },
  ];
  assert.deepEqual(matching(entries, "canvas").map((e) => e.name), ["Canvas Size…", "Rotate Canvas 90° Clockwise"]);
  assert.deepEqual(matching(entries, "rot canvas").map((e) => e.name), ["Rotate Canvas 90° Clockwise"]);
  assert.equal(matching(entries, "").length, 3);
  assert.equal(matching(entries, "zzz").length, 0);
});
