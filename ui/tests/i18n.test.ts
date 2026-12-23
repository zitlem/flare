import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { BRUSHES } from "../src/brushes.ts";
import { DICTIONARIES, translateMessage } from "../src/i18n.ts";

const { en, ru, es } = DICTIONARIES;
const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const places = (text: string) => (text.match(/\{\w+\}/g) ?? []).sort();

test("Russian and Spanish have every text, with the same blanks", () => {
  for (const [name, words] of Object.entries({ ru, es })) {
    assert.deepEqual(Object.keys(words), Object.keys(en), name);
    for (const [key, value] of Object.entries(words)) {
      assert.ok(value, `${name}: ${key}`);
      assert.deepEqual(places(value), places(key), `${name}: ${key}`);
    }
  }
});

test("every text the interface asks for is in the language files", () => {
  const missing: string[] = [];
  for (const file of readdirSync(new URL("../src/", import.meta.url)).filter((f) => f.endsWith(".ts"))) {
    for (const [, literal] of read(`../src/${file}`).matchAll(/(?<![\w.])t\(("(?:[^"\\]|\\.)*")/g)) {
      const key = JSON.parse(literal) as string;
      if (!(key in en)) missing.push(`${file}: ${key}`);
    }
  }
  const menu = read("../../apps/desktop/src/menu.rs");
  for (const [, key] of menu.matchAll(/Some\(\(\s*"[\w-]+",\s*"([^"]+)"/g)) if (!(key in en)) missing.push(`menu: ${key}`);
  for (const key of BRUSHES.flatMap(([category, names]) => [category, ...names])) if (!(key in en)) missing.push(`brush: ${key}`);
  assert.deepEqual(missing, []);
});

test("no plain text is left in the panels and windows", () => {
  // Buttons, fields, checks and headings must be given looked-up words.
  const plain = /(?:\b(?:button|number|check)\(|h\("h3", \{\}, |textContent: |title: |placeholder: )"([A-Z][^"]+)"/g;
  const left: string[] = [];
  for (const file of readdirSync(new URL("../src/", import.meta.url)).filter((f) => f.endsWith(".ts"))) {
    for (const [, text] of read(`../src/${file}`).matchAll(plain)) left.push(`${file}: ${text}`);
  }
  assert.deepEqual(left, []);
});

test("an engine message is translated phrase by phrase", () => {
  const message = "Imported from Fireworks. Not carried over, or only roughly: some image masks. The original file will not be changed.";
  const said = translateMessage(message, ru);
  assert.ok(said.includes(ru["some image masks"]) && !said.includes("Imported from"), said);
});
