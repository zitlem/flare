import assert from "node:assert/strict";
import { test } from "node:test";
import { printedWidth, printScale } from "../src/print.ts";

test("a page prints at its size in inches, and sharp but not too large", () => {
  const page = { index: 0, width: 960, height: 480, ppi: 96 };
  assert.equal(printedWidth(page), "10.0000in");
  assert.ok(printScale(page) > 3 && printScale(page) <= 4);
  const huge = { index: 0, width: 30_000, height: 30_000, ppi: 72 };
  assert.ok(30_000 * printScale(huge) <= 16_000 && (30_000 * printScale(huge)) ** 2 <= 40_000_001);
});
