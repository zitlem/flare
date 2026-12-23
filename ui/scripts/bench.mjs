// Times the engine as built for the app (WebAssembly) on the heavy test drawings, and records
// a hash of every picture it makes so that a faster engine can be checked against a slower one.
//
//   cargo run --release -p flare-format --example heavy -- target/bench   (from the root)
//   npm run wasm && node scripts/bench.mjs before
//   node scripts/bench.mjs after before        compares pictures with an earlier run
//
// Node runs the same WebAssembly as the app, but not in the app's web view, so take the times
// as relative. Copying a frame to the canvas, passing files to and from the disk and drawing
// the panels are not included.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
const folder = `${root}target/bench`;
const SCENES = ["shapes", "effects", "bitmaps", "pages"];
// A Retina-sized window.
const WIDTH = 2400;
const HEIGHT = 1500;

const hash = (bytes) => createHash("sha256").update(bytes).digest("hex").slice(0, 16);

/** One scene, in a process of its own so that its memory is its own. */
async function scene(name) {
  const { initSync, Engine } = await import("../src/pkg/flare_wasm.js");
  const wasm = initSync({ module: readFileSync(new URL("../src/pkg/flare_wasm_bg.wasm", import.meta.url)) });
  const engine = new Engine();
  engine.add_font(new Uint8Array(readFileSync("/System/Library/Fonts/Helvetica.ttc")));

  const times = {};
  const pictures = {};
  const memory = {};
  /** The middle time of several runs, in milliseconds. */
  const time = (what, runs, work) => {
    const taken = [];
    for (let i = 0; i < runs; i++) {
      const start = performance.now();
      work(i);
      taken.push(performance.now() - start);
    }
    taken.sort((a, b) => a - b);
    times[what] = taken[Math.floor(taken.length / 2)];
  };
  const megabytes = () => Math.round(wasm.memory.buffer.byteLength / (1 << 20));

  const file = new Uint8Array(readFileSync(`${folder}/${name}.fl.png`));
  time("open", 3, () => {
    engine.close(1);
    engine.open_file(1, file, `${name}.fl.png`);
  });
  memory.opened = megabytes();
  const doc = JSON.parse(engine.state(1));
  const fit = Math.min((WIDTH - 96) / doc.width, (HEIGHT - 96) / doc.height);

  const frame = () => new Uint8Array(wasm.memory.buffer, engine.pixels_ptr(), WIDTH * HEIGHT * 4);
  const render = (scale, tx, ty) => engine.render(1, scale, tx, ty, WIDTH, HEIGHT, 2, true, false);

  time("first frame", 1, () => render(fit, 48, 48));
  pictures.fit = hash(frame());
  time("frame, fitted", 7, () => render(fit, 48, 48));
  time("pan at 4x", 15, (i) => render(fit * 4, -600 - i * 40, -400 - i * 25));
  pictures.zoomed = hash(frame());
  time("zoom", 12, (i) => render(fit * (0.6 + i * 0.25), 48 - i * 90, 48 - i * 60));
  pictures.zooming = hash(frame());
  time("state", 9, () => engine.state(1));

  // Drag the square on top, as the interface does: the event, the panels, then a frame.
  const press = 250;
  engine.pointer(1, 0, press, press, false, false, fit);
  time("drag step", 15, (i) => {
    engine.pointer(1, 1, press + i * 12, press + i * 7, false, false, fit);
    engine.state(1);
    render(fit, 48, 48);
  });
  pictures.dragging = hash(frame());
  time("drag step, engine only", 15, (i) => {
    engine.pointer(1, 1, press + 200 + i, press + 100, false, false, fit);
    engine.state(1);
  });
  time("drop", 1, () => {
    engine.pointer(1, 2, press + 214, press + 100, false, false, fit);
    engine.state(1);
  });

  time("edit (nudge)", 25, () => {
    engine.command(1, '{"cmd":"nudge","dx":1,"dy":0}');
    engine.state(1);
  });
  memory.after_edits = megabytes();
  time("undo", 15, () => {
    engine.command(1, '{"cmd":"undo"}');
    engine.state(1);
  });
  time("redo", 15, () => {
    engine.command(1, '{"cmd":"redo"}');
    engine.state(1);
  });
  render(fit, 48, 48);
  pictures.edited = hash(frame());

  let saved;
  time("first save", 1, () => (saved = engine.save(1)));
  pictures.saved = hash(saved);
  time("save again", 3, () => (saved = engine.save(1)));
  pictures.savedAgain = hash(saved);
  // As the app does every 15 seconds while there are changes. An engine without a method of
  // its own for it saves in full.
  const autosave = () => (engine.autosave ? engine.autosave(1) : engine.save(1));
  let kept;
  time("autosave", 3, () => (kept = autosave()));
  // What is recovered from it must look like the drawing it was made from.
  engine.open_file(2, kept, "kept.fl.png");
  pictures.recovered = hash(engine.export(2, '{"format":"png"}', 0.25));
  engine.close(2);
  let out;
  const settings = JSON.stringify({ format: "png" });
  time("export PNG", 3, () => (out = engine.export(1, settings, 1)));
  pictures.exported = hash(out);
  memory.peak = megabytes();
  // Last, so that the pictures above do not depend on it.
  time("nudge all selected", 3, () => {
    engine.command(1, '{"cmd":"selectAll"}');
    engine.command(1, '{"cmd":"nudge","dx":1,"dy":0}');
    engine.state(1);
  });
  render(fit, 48, 48);
  pictures.nudgedAll = hash(frame());
  return { times, pictures, memory };
}

const [first = "run", against] = process.argv.slice(2);
if (first === "--scene") {
  process.stdout.write(JSON.stringify(await scene(against)));
} else {
  const results = {};
  for (const name of SCENES) {
    if (!existsSync(`${folder}/${name}.fl.png`)) throw new Error(`Make the drawings first: ${folder}/${name}.fl.png`);
    const out = execFileSync(process.execPath, [fileURLToPath(import.meta.url), "--scene", name], {
      maxBuffer: 1 << 24,
    });
    results[name] = JSON.parse(out.toString());
    console.log(`\n${name}`);
    for (const [what, ms] of Object.entries(results[name].times)) console.log(`  ${what.padEnd(24)}${ms.toFixed(1)} ms`);
    for (const [what, mb] of Object.entries(results[name].memory)) console.log(`  memory, ${what.padEnd(16)}${mb} MB`);
  }
  writeFileSync(`${folder}/${first}.json`, JSON.stringify(results, null, 2));
  if (against) {
    const old = JSON.parse(readFileSync(`${folder}/${against}.json`, "utf8"));
    const changed = SCENES.flatMap((name) =>
      Object.entries(results[name].pictures)
        .filter(([what, sum]) => old[name].pictures[what] !== sum)
        .map(([what]) => `${name}: ${what}`),
    );
    console.log(changed.length ? `\nPICTURES CHANGED: ${changed.join(", ")}` : `\nAll pictures match "${against}".`);
    if (changed.length) process.exitCode = 1;
  }
}
