import assert from "node:assert/strict";
import { test } from "node:test";
import { asUnit, inUnit, pixelsPer } from "../src/units.ts";

test("lengths convert by the resolution", () => {
  assert.equal(pixelsPer("px", 300), 1);
  assert.equal(pixelsPer("in", 300), 300);
  assert.equal(inUnit(1920, "in", 96), 20);
  assert.equal(inUnit(96, "cm", 96), 2.54);
  assert.equal(inUnit(96, "mm", 96), 25.4);
  assert.equal(inUnit(96, "pt", 96), 72);
  assert.equal(inUnit(96, "pc", 96), 6);
});

test("an unknown unit is pixels", () => {
  assert.equal(asUnit("cm"), "cm");
  assert.equal(asUnit(null), "px");
  assert.equal(asUnit("furlong"), "px");
});
