// Fails when a feature is added that an AI agent cannot reach. For a new one, add it to
// src/mcp-menu.ts, tests/mcp-engine.json, e2e/tools.ts or the native mcp_tools.json.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { AGENT_MENU, NOT_FOR_AGENTS } from "../src/mcp-menu.ts";
import { LOCAL, TOOLS } from "../src/toolbar.ts";
import { GESTURES } from "../e2e/tools.ts";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const sorted = (list: Iterable<string>) => [...list].sort();

test("every menu item is offered to agents or says why not", () => {
  const rust = read("../../apps/desktop/src/menu.rs").split("#[cfg(test)]")[0];
  const ids = new Set([
    ...[...rust.matchAll(/Some\(\(\s*"([\w-]+)",/g)].map((m) => m[1]),
    ...[...rust.matchAll(/with_id\(app, "([\w-]+)"/g)].map((m) => m[1]),
  ]);
  assert.deepEqual(sorted([...AGENT_MENU, ...Object.keys(NOT_FOR_AGENTS)]), sorted(ids));
});

test("every menu item offered to agents does something in the window", () => {
  const commands = read("../src/main.ts").split("const commands: Record<string, () => void> = {")[1].split("\n};")[0];
  const keys = new Set([...commands.matchAll(/^ {2}"?([\w-]+)"?:/gm)].map((m) => m[1]));
  assert.deepEqual(AGENT_MENU.filter((id) => !keys.has(id)), []);
});

test("every engine function has a way in for agents or a reason not to", () => {
  const source = read("../../crates/wasm/src/lib.rs").split("impl Engine {")[1];
  const functions = new Set([...source.matchAll(/^ {4}pub fn (\w+)/gm)].map((m) => m[1]));
  const ways = JSON.parse(read("./mcp-engine.json")) as Record<string, string>;
  assert.deepEqual(sorted(Object.keys(ways)), sorted(functions));
  const tools = (JSON.parse(read("../../apps/desktop/src/mcp_tools.json")) as { name: string }[]).map((x) => x.name);
  for (const [name, way] of Object.entries(ways)) assert.ok([...tools, "exclude"].includes(way.split(":")[0]), `${name}: ${way}`);
});

test("every toolbar tool can be used by agents and has an app test", () => {
  const ids = TOOLS.map((x) => x.id);
  assert.deepEqual(sorted(Object.keys(GESTURES)), sorted(ids));
  const tools = JSON.parse(read("../../apps/desktop/src/mcp_tools.json")) as { name: string; inputSchema: any }[];
  const said = tools.find((x) => x.name === "pointer")!.inputSchema.properties.tool.description as string;
  const named = new Set(said.split(/[^A-Za-z]+/));
  assert.deepEqual(ids.filter((id) => !LOCAL.has(id) && !named.has(id)), []);
  for (const id of ids) assert.equal(!!GESTURES[id].skip, LOCAL.has(id), id);
});
