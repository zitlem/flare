import assert from "node:assert/strict";
import { test } from "node:test";
import { DICTIONARIES } from "../src/i18n.ts";
import { ART, fitted, svgOf } from "../src/clipart.ts";
import { PAPERS, template, TEMPLATES } from "../src/templates.ts";

test("every template is a page of the paper's size, on every paper", () => {
  for (const [kind] of TEMPLATES) {
    for (const [paper, [w, h]] of Object.entries(PAPERS)) {
      const svg = template(kind, paper);
      assert.ok(svg.includes(`width="${w}" height="${h}"`), `${kind} ${paper}`);
      assert.ok(!/NaN|undefined/.test(svg), `${kind} ${paper}`);
    }
  }
});

test("every clipart piece has a name in the language files and fits its box", () => {
  for (const art of ART) {
    assert.ok(art.name in DICTIONARIES.en, art.name);
    assert.ok(svgOf(art).includes(art.body));
    assert.ok(!fitted(art.id, 0, 0, 100, 100).includes("NaN"), art.id);
  }
});
