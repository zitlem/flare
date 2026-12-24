// Tries the features in the running app, through AI control. Build the app first
// (`npm run app`), then `npm run e2e`. A Flare window opens for a minute and closes again.
// It runs with a home folder of its own, so your drawings are not touched. It starts the
// program under another name, which keeps the window's own storage apart from the app's.

import { spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { deflateSync, inflateSync } from "node:zlib";
import { GESTURES } from "./tools.ts";

const root = fileURLToPath(new URL("../../", import.meta.url));
const app = process.env.FLARE_APP ??
  [`${root}target/release/flare`, `${root}target/release/flare.exe`].find(existsSync)!;
// Short, since the path of a socket may not be long.
const home = mkdtempSync(process.platform === "win32" ? `${process.env.TEMP}\\fl-` : "/tmp/fl-");
const files = `${home}/files`;
mkdirSync(files);
mkdirSync(`${home}/Flare`);
const allow = (enabled: boolean) => writeFileSync(`${home}/Flare/mcp.json`, JSON.stringify({ enabled, folder: files }));
allow(true);
// The labels the tests look for are the English ones.
writeFileSync(`${home}/Flare/settings.json`, JSON.stringify({ "flare.language": "en" }));
const copy = `${home}/flare-e2e${process.platform === "win32" ? ".exe" : ""}`;
copyFileSync(app, copy);
const env = { ...process.env, HOME: home, USERPROFILE: home };

const window = spawn(copy, [], { env, stdio: "ignore" });
const agent = spawn(copy, ["mcp"], { env, stdio: ["pipe", "pipe", "inherit"] });
const replies = new Map<number, (value: any) => void>();
createInterface({ input: agent.stdout! }).on("line", (line) => {
  const reply = JSON.parse(line);
  replies.get(reply.id)?.(reply.result ?? reply.error);
});
let next = 0;
const request = (method: string, params: object) =>
  new Promise<any>((resolve) => {
    replies.set(++next, resolve);
    agent.stdin!.write(`${JSON.stringify({ jsonrpc: "2.0", id: next, method, params })}\n`);
  });

async function raw(name: string, args: object = {}) {
  const result = await request("tools/call", { name, arguments: args });
  return { failed: result.isError as boolean, text: result.content[0].text as string };
}
async function call(name: string, args: object = {}): Promise<any> {
  const { failed, text } = await raw(name, args);
  if (failed) throw new Error(`${name} ${JSON.stringify(args)}: ${text}`);
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const run = (cmd: string, args: object = {}) => call("run_command", { command: { cmd, ...args } });
const inspect = () => call("inspect");
const controls = (): Promise<{ ref: number; label: string; kind: string; value?: unknown }[]> => call("ui", { action: "list" });
const check = (condition: unknown, what: string) => {
  if (!condition) throw new Error(what);
};

/** Closes whatever a feature left open. */
async function dismiss() {
  for (let i = 0; i < 4; i++) {
    const open = (await inspect()).dialog;
    const list = await controls();
    const way = list.find((c) => ["Cancel", "Close", "×"].includes(c.label)) ?? (open ? list.find((c) => c.label === "OK") : undefined);
    if (!way) return;
    await call("ui", { action: "click", ref: way.ref, label: way.label });
  }
}

const fresh = () => call("file", { action: "new", width: 400, height: 300 });
const draw = (tool: string, points: number[][]) => call("pointer", { tool, points });
const shape = async () => {
  await draw("rect", [[100, 100], [300, 250]]);
  await run("setTool", { tool: "select" });
};

// A red ring on nothing, as a PNG, without needing a picture in the repository.
function crc(bytes: Buffer) {
  let c = ~0;
  for (const byte of bytes) {
    c ^= byte;
    for (let i = 0; i < 8; i++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
  }
  return ~c >>> 0;
}
function chunk(type: string, data: Buffer) {
  const body = Buffer.concat([Buffer.from(type), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc(body), body.length + 4);
  return out;
}
function ring(side: number) {
  const rows = Buffer.alloc((side * 4 + 1) * side);
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) {
      const d = Math.hypot(x - side / 2, y - side / 2);
      if (d > side * 0.2 && d < side * 0.4) rows.set([200, 0, 0, 255], y * (side * 4 + 1) + 1 + x * 4);
    }
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(side, 0);
  head.writeUInt32BE(side, 4);
  head.set([8, 6, 0, 0, 0], 8);
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), chunk("IHDR", head), chunk("IDAT", deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}
writeFileSync(`${files}/ring.png`, ring(120));

/** The alpha of one pixel of an exported PNG. */
function alphaAt(path: string, px: number, py: number): number {
  const png = readFileSync(path);
  const width = png.readUInt32BE(16);
  const data: Buffer[] = [];
  for (let at = 8; at < png.length; at += png.readUInt32BE(at) + 12) {
    if (png.toString("latin1", at + 4, at + 8) === "IDAT") data.push(png.subarray(at + 8, at + 8 + png.readUInt32BE(at)));
  }
  const rows = inflateSync(Buffer.concat(data));
  const stride = width * 4;
  const out = Buffer.alloc(stride * (py + 1));
  for (let y = 0; y <= py; y++) {
    const filter = rows[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? out[y * stride + x - 4] : 0;
      const b = y ? out[(y - 1) * stride + x] : 0;
      const c = x >= 4 && y ? out[(y - 1) * stride + x - 4] : 0;
      const p = a + b - c;
      const paeth = Math.abs(p - a) <= Math.abs(p - b) && Math.abs(p - a) <= Math.abs(p - c) ? a : Math.abs(p - b) <= Math.abs(p - c) ? b : c;
      out[y * stride + x] = rows[y * (stride + 1) + 1 + x] + [0, a, b, (a + b) >> 1, paeth][filter];
    }
  }
  return out[py * stride + px * 4 + 3];
}

let failures = 0;
let passed = 0;
async function test(name: string, body: () => Promise<unknown>) {
  try {
    await body();
    passed++;
  } catch (error) {
    failures++;
    console.log(`FAIL ${name}: ${(error as Error).message.slice(0, 400)}`);
    await dismiss().catch(() => {});
  }
}

async function main() {
  for (let i = 0; ; i++) {
    const { failed, text } = await raw("inspect");
    if (!failed && JSON.parse(text).drawing) break;
    check(i < 60, `the app did not answer: ${text}`);
    await sleep(500);
  }

  const { items } = await call("menu");
  // Full screen is left out: it would take over the screen of whoever runs the tests.
  for (const id of (items as string[]).filter((i) => i !== "fullscreen")) {
    await test(`menu ${id}`, async () => {
      await fresh();
      await shape();
      await call("menu", { id });
      const { status } = await inspect();
      check(!/error|failed|could not|not connected/i.test(status ?? ""), `status says ${status}`);
      await dismiss();
    });
  }

  for (const [tool, gesture] of Object.entries(GESTURES)) {
    await test(`tool ${tool}`, async () => {
      await fresh();
      if (gesture.setup === "shape") await shape();
      if (gesture.setup === "picture") await call("file", { action: "place", path: "ring.png" });
      const { failed, text } = await raw("pointer", { tool, points: gesture.points ?? [[10, 10]] });
      check(failed === !!gesture.skip, text);
      await dismiss();
    });
  }

  await test("every control in the panels has a name", async () => {
    await fresh();
    await shape();
    const nameless = (await controls()).filter((c) => !c.label);
    check(!nameless.length, `no name: ${JSON.stringify(nameless)}`);
  });

  await test("polygon sides show before drawing, and 3 makes a triangle", async () => {
    await fresh();
    await run("setTool", { tool: "polygon" });
    const sides = (await controls()).find((c) => c.label.startsWith("Sides"));
    check(sides, "no Sides box");
    await call("ui", { action: "set", ref: sides!.ref, value: 3 });
    await draw("polygon", [[200, 150], [260, 150]]);
    check((await inspect()).selection.sides === 3, "not three sides");
  });

  await test("locked proportions hold when a corner is dragged", async () => {
    await fresh();
    await shape();
    const lock = (await controls()).find((c) => c.label === "Lock proportions")!;
    await call("ui", { action: "set", ref: lock.ref, value: true });
    await draw("select", [[300, 250], [360, 255]]);
    const { width, height } = (await inspect()).selection;
    await call("ui", { action: "set", ref: (await controls()).find((c) => c.label === "Lock proportions")!.ref, value: false });
    check(width > 210 && Math.abs(width / height - 4 / 3) < 0.02, `${width} by ${height}`);
  });

  await test("a canvas preset fills the size, and is then the most recent", async () => {
    await fresh();
    const list = async () => (await call("ui", { action: "list" })) as { ref: number; label: string; options?: string[] }[];
    const choose = async (pick: (options: string[]) => string) => {
      await call("menu", { id: "canvas-size" });
      const preset = (await list()).find((c) => c.label.startsWith("Preset"))!;
      await call("ui", { action: "set", ref: preset.ref, value: pick(preset.options!) });
      await call("ui", { action: "click", ref: (await list()).find((c) => c.label === "OK")!.ref });
      const { width, height } = await inspect();
      check(width === 1050 && height === 600, `${width} by ${height}`);
    };
    // The last preset is the business card, 3.5 by 2 inches at 300.
    await choose((options) => options[options.length - 1]);
    await run("setCanvas", { width: 400, height: 300 });
    // The first after "Custom" is the size used last.
    await choose((options) => options[1]);
  });

  await test("new drawings start from the last size, and width and height swap", async () => {
    const list = async () => (await call("ui", { action: "list" })) as { ref: number; label: string; value?: string }[];
    const click = async (start: string) =>
      call("ui", { action: "click", ref: (await list()).find((c) => c.label.startsWith(start))!.ref });
    const value = async (start: string) => (await list()).find((c) => c.label.startsWith(start))!.value;
    await fresh();
    await call("menu", { id: "new" });
    await click("⇄");
    const [wide, tall] = [await value("Width"), await value("Height")];
    await click("Create");
    await call("menu", { id: "new" });
    check((await value("Width")) === wide && (await value("Height")) === tall, "the last size was not kept");
    await dismiss();
  });

  await test("a template is picked from its pictures and opens as a drawing", async () => {
    await fresh();
    await call("menu", { id: "new-template" });
    const press = async (start: string) =>
      call("ui", { action: "click", ref: (await controls()).find((c) => c.label.startsWith(start))!.ref });
    await press("Certificate");
    await press("Create");
    await sleep(600);
    const state = await inspect();
    check(state.width === 1650 && state.height === 1275, `${state.width} by ${state.height}`);
    check(state.objects.length > 10, "nothing on it");
  });

  await test("the search finds a command and runs it", async () => {
    await fresh();
    await call("menu", { id: "find-tool" });
    const field = (await controls()).find((c) => c.kind === "text")!;
    await call("ui", { action: "set", ref: field.ref, value: "page grid" });
    const found = (await controls()).find((c) => c.label.startsWith("Page Grid"))!;
    await call("ui", { action: "click", ref: found.ref });
    await sleep(400);
    check((await inspect()).dialog === "Page Grid", "not opened");
    await dismiss();
  });

  await test("keeping the printed size scales the drawing with the resolution", async () => {
    await fresh();
    await shape();
    await call("menu", { id: "image-size" });
    const list = async () => (await call("ui", { action: "list" })) as { ref: number; label: string }[];
    const set = async (start: string, value: unknown) =>
      call("ui", { action: "set", ref: (await list()).find((c) => c.label.startsWith(start))!.ref, value });
    await set("Keep the printed size", true);
    await set("Pixels/inch", 192);
    await call("ui", { action: "click", ref: (await list()).find((c) => c.label === "OK")!.ref });
    await sleep(300);
    const state = await inspect();
    check(state.width === 800 && state.height === 600, `${state.width} by ${state.height}`);
    await call("menu", { id: "image-size" });
    await set("Keep the printed size", false);
    await dismiss();
  });

  await test("the page grid window is filled in and closes", async () => {
    await fresh();
    await call("menu", { id: "page-grid" });
    const ok = (await controls()).find((c) => c.label === "OK")!;
    await call("ui", { action: "click", ref: ok.ref });
    check(!(await inspect()).dialog, "still open");
  });

  await test("a sticker sheet is made, filled and filled all over", async () => {
    await fresh();
    await call("menu", { id: "sticker-sheet" });
    await call("ui", { action: "click", ref: (await controls()).find((c) => c.label === "OK")!.ref });
    await sleep(300);
    type Row = { id: number; name: string; kind: string };
    const rows = async (): Promise<Row[]> => (await inspect()).objects;
    const slots = (await rows()).filter((o) => o.name === "Placeholder");
    check(slots.length >= 4, `${slots.length} placeholders`);
    const pictures = async () => (await rows()).filter((o) => o.kind === "image").length;
    await call("file", { action: "place", path: "ring.png", slot: slots[0].id });
    check((await pictures()) === 1, "not placed");
    await run("select", { id: slots[0].id, add: false });
    check((await inspect()).selection.holder.type === "slot", "not a placeholder");
    await run("fillAll");
    check((await pictures()) === slots.length, `${await pictures()} of ${slots.length} filled`);
    await call("file", { action: "export", path: "sheet.png" });
  });

  await test("the layer buttons move and copy a layer", async () => {
    await fresh();
    await call("menu", { id: "add-layer" });
    const layers = async (): Promise<string[]> =>
      (await inspect()).objects.filter((o: { kind: string }) => o.kind === "layer").map((o: { name: string }) => o.name);
    const before = await layers();
    const press = async (label: string) =>
      call("ui", { action: "click", ref: (await controls()).find((c) => c.label === label)!.ref });
    await press("Move down");
    check((await layers()).join() === [...before].reverse().join(), `order ${await layers()}`);
    await press("Duplicate");
    check((await layers()).length === before.length + 1, "not copied");
  });

  await test("Convert to Path takes text apart by letter", async () => {
    await fresh();
    await call("file", { action: "text", words: "Bio" });
    await run("convertToPath");
    const letters = (await inspect()).objects.filter((o: { name: string }) => o.name === "Letter");
    check(letters.length === 3, `${letters.length} letters`);
  });

  await test("a traced picture keeps see-through parts, also under a shadow", async () => {
    await fresh();
    await call("file", { action: "new", width: 120, height: 120 });
    await run("setBackground", { color: [0, 0, 0, 0] });
    await call("file", { action: "place", path: "ring.png" });
    await call("trace", { colors: 8 });
    await run("setEffects", { effects: [{ type: "shadow", dx: 3, dy: 3, blur: 1, color: [0, 0, 0, 200] }] });
    await call("file", { action: "export", path: "traced.png", overwrite: false });
    check(alphaAt(`${files}/traced.png`, 2, 2) === 0, "the corner is filled");
    check(alphaAt(`${files}/traced.png`, 60, 24) === 255, "the ring is missing");
  });

  await test("a drawing can be saved and opened again", async () => {
    await fresh();
    await shape();
    await call("file", { action: "save", path: "a.fl.png" });
    await call("file", { action: "close" });
    await call("file", { action: "open", path: "a.fl.png" });
    check((await inspect()).drawing === "a", "not opened");
  });

  for (const format of ["png", "jpg", "webp", "gif", "svg", "pdf", "psd"]) {
    await test(`export ${format}`, async () => {
      await fresh();
      await shape();
      await call("file", { action: "export", path: `out.${format}` });
      check(readFileSync(`${files}/out.${format}`).length > 50, "empty file");
    });
  }

  await test("web export writes its files", async () => {
    await fresh();
    await shape();
    await run("sliceSelection", { hotspot: false });
    for (const kind of ["slices", "table", "sprites", "html"]) {
      mkdirSync(`${files}/${kind}`);
      await call("file", { action: "exportFolder", kind, path: kind });
    }
    check(existsSync(`${files}/html/index.html`), "no index.html");
  });

  await test("an agent stays inside its limits", async () => {
    for (const [name, args] of [
      ["file", { action: "save", path: "../out.fl.png" }],
      ["file", { action: "open", path: "/etc/hosts" }],
      ["file", { action: "export", path: "out.png" }],
      ["file", { action: "export", path: "run.sh" }],
      ["menu", { id: "quit" }],
      ["menu", { id: "ai-control" }],
    ] as const) {
      check((await raw(name, args)).failed, `allowed: ${name} ${JSON.stringify(args)}`);
    }
    allow(false);
    const off = await raw("inspect");
    allow(true);
    check(off.failed, "answered while off");
  });
}

const limit = setTimeout(() => {
  console.log("FAIL the run took too long");
  window.kill();
  agent.kill();
  process.exit(1);
}, 300_000);
try {
  await main();
} catch (error) {
  failures++;
  console.log(`FAIL ${(error as Error).message}`);
}
clearTimeout(limit);
window.kill();
agent.kill();
console.log(`${passed} passed, ${failures} failed (files in ${home})`);
process.exitCode = failures ? 1 : 0;
