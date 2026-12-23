import assert from "node:assert/strict";
import { test } from "node:test";
import { move, tidy } from "../src/panel-order.ts";

test("a saved arrangement is made usable", () => {
  const a = tidy({ width: 9999, order: ["history-box", "gone", "history-box"], hidden: ["gone", "pages"] });
  assert.deepEqual(a.order, ["history-box", "pages", "properties", "layers-box", "library-box"]);
  assert.deepEqual(a.hidden, ["pages"]);
  assert.equal(a.width, 560);
  assert.equal(a.side, "right");
});

test("moving a panel shifts the others along", () => {
  assert.deepEqual(move(["a", "b", "c"], "c", 0), ["c", "a", "b"]);
  assert.deepEqual(move(["a", "b", "c"], "a", 2), ["b", "c", "a"]);
});

test("floating, tabs and closed sections are kept, and nonsense is not", () => {
  const a = tidy({ loose: true, tabs: true, tab: "history-box", collapsed: ["Fill"], at: { x: -5, y: 40 } });
  assert.deepEqual([a.loose, a.tabs, a.tab, a.collapsed, a.at], [true, true, "history-box", ["Fill"], { x: 0, y: 40 }]);
  const b = tidy({ tab: "pages", collapsed: "Fill" as unknown as string[] });
  assert.deepEqual([b.loose, b.tabs, b.tab, b.collapsed, b.at], [false, false, "properties", [], null]);
});
