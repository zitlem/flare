import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { test } from "node:test";
import { categoryName, covering, fitted, lettering, pieces } from "../src/clipart.ts";
import { DECOR, PAPERS, template, TEMPLATES } from "../src/templates.ts";

const FOLDERS = ["animals", "holidays", "nature", "storybook"];
const art = (name: string) => FOLDERS.map((folder) => new URL(`../src/starter/${folder}/${name}.svg`, import.meta.url));

test("every template is a page of the paper's size, on every paper", () => {
  for (const [kind] of TEMPLATES) {
    for (const [paper, [w, h]] of Object.entries(PAPERS)) {
      const svg = template(kind, paper);
      assert.ok(svg.includes(`width="${w}" height="${h}"`), `${kind} ${paper}`);
      assert.ok(!/NaN|undefined/.test(svg), `${kind} ${paper}`);
    }
  }
});

test("every piece a template is decorated with is there", () => {
  for (const name of Object.values(DECOR).flat()) assert.ok(art(name).some((url) => existsSync(url)), name);
});

test("files become pieces with their views in order, and fit a box", () => {
  const found = pieces({
    "./art/people/girl--back.svg": "b",
    "./art/people/girl.svg": "a",
    "./art/nature/oak_tree.svg": "t",
  });
  assert.deepEqual(found.map((p) => [p.name, p.category, p.views.map((v) => v[0])]), [
    ["Girl", "people", ["front", "back"]],
    ["Oak tree", "nature", ["front"]],
  ]);
  const placed = fitted('<svg viewBox="0 0 50 100"><rect/></svg>', 0, 0, 100, 100);
  assert.equal(placed, '<g transform="translate(25 0) scale(1)"><rect/></g>');
  assert.equal(fitted("", 0, 0, 1, 1), "");
});

test("a scene is cut to the canvas's shape and covers it", () => {
  const svg = covering('<svg width="1920" height="1080" viewBox="0 0 1920 1080"><rect/></svg>', 1000, 1000);
  assert.equal(svg, '<svg width="1000" height="1000" viewBox="420 0 1080 1080"><rect/></svg>');
});

test("the same file name in two categories makes two pieces", () => {
  const found = pieces({ "./art/nature/leaves.svg": "a", "./art/frames/leaves.svg": "b" });
  assert.equal(found.length, 2);
});

test("letters are called by themselves and keep the alphabet's order", () => {
  const names = ["russian_zhe", "russian_yo", "russian_ya", "russian_a", "english_b", "number_7"].map((id) => lettering(id)!);
  assert.deepEqual(names.sort((a, b) => a.place.localeCompare(b.place)).map((n) => n.name), ["B", "А", "Ё", "Ж", "Я", "7"]);
  assert.equal(lettering("oak_tree"), null);
});

test("a category is named in the person's language, or as nearly as it can be", () => {
  const c = { category: "textures", name: { en: "Textures", ru: "Текстуры" } };
  assert.equal(categoryName(c, "ru"), "Текстуры");
  assert.equal(categoryName(c, "es"), "Textures");
  assert.equal(categoryName({ category: "models", name: {} }, "en"), "Models");
});
