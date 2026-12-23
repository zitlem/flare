import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { BRUSHES } from "../src/brushes.ts";

test("the interface lists the same brushes as the core", () => {
  const source = readFileSync(new URL("../../crates/model/src/brush.rs", import.meta.url), "utf8");
  const table = source.slice(source.indexOf("pub const PRESETS"), source.indexOf("];\n", source.indexOf("pub const PRESETS")));
  const quoted = [...table.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(quoted, BRUSHES.flatMap(([category, names]) => [category, ...names]));
});
