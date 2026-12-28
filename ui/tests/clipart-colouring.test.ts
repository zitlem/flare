import assert from "node:assert/strict";
import test from "node:test";
import { type Category, isColoring, shortName } from "../src/clipart.ts";

const painted: Category = { category: "animals", name: { en: "Animals" } };
const lines: Category = {
  category: "coloring_animals",
  name: { en: "Colouring: animals", ru: "Раскраски: животные" },
  coloring: true,
};

test("only folders listed for colouring are colouring pieces", () => {
  assert.equal(isColoring([painted, lines], "coloring_animals"), true);
  assert.equal(isColoring([painted, lines], "animals"), false);
  assert.equal(isColoring([painted, lines], "not_listed"), false);
});

test("a colouring category drops the prefix older versions need", () => {
  assert.equal(shortName(lines, "en"), "Animals");
  assert.equal(shortName(lines, "ru"), "Животные");
  assert.equal(shortName(painted, "en"), "Animals");
});
