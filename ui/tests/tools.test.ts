import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { TOOLS } from "../src/toolbar.ts";

test("every tool the toolbar sends is one the engine knows by that name", () => {
  const source = readFileSync(new URL("../../crates/edit/src/tools.rs", import.meta.url), "utf8");
  const start = source.indexOf("pub enum Tool {");
  const body = source.slice(start, source.indexOf("\n}", start));
  const known = [...body.matchAll(/(?:#\[serde\(rename = "(\w+)"\)\]\s*)?\n    ([A-Z]\w*),/g)].map(
    ([, renamed, name]) => renamed ?? name.toLowerCase(),
  );
  // These are the interface's own and never reach the engine.
  const local = ["hand", "zoom", "eyedropper"];
  assert.deepEqual(TOOLS.map((t) => t.id).filter((id) => !local.includes(id) && !known.includes(id)), []);
});
