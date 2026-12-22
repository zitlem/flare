import { Backend, c2d, glCanvas, Renderer, View, viewAt } from "./render";

const FRAMES = 180;
const WARMUP = 10;

type Scenario = { name: string; view: (t: number, w: number, h: number) => View };

function scenarios(): Scenario[] {
  const { w: ww, h: wh } = Renderer.world();
  const pan = (zoom: number) => (t: number, w: number, h: number) =>
    viewAt(w, h, zoom, ww * (0.5 + 0.25 * Math.cos(t * 6.283)), wh * (0.5 + 0.25 * Math.sin(t * 6.283)));
  return [
    { name: "pan, all shapes in view", view: (t, w, h) => viewAt(w, h, 1, ww / 2 + 300 * Math.sin(t * 6.283), wh / 2) },
    { name: "pan at 4x", view: pan(4) },
    { name: "zoom 0.5x to 32x", view: (t, w, h) => viewAt(w, h, 0.5 * 64 ** t, ww / 2, wh / 2) },
    { name: "pan at 32x", view: pan(32) },
  ];
}

const frame = () => new Promise<number>((r) => requestAnimationFrame(r));

function stats(xs: number[]) {
  const s = [...xs].sort((a, b) => a - b);
  const q = (p: number) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  const mean = s.reduce((a, b) => a + b, 0) / s.length;
  return { mean: +mean.toFixed(2), p50: q(0.5), p95: q(0.95), max: s[s.length - 1] };
}

async function run(r: Renderer, backend: Backend, w: number, h: number, sc: Scenario) {
  const work: number[] = [];
  const gaps: number[] = [];
  let drawn = 0;
  let last = await frame();
  for (let i = -WARMUP; i < FRAMES; i++) {
    const t0 = performance.now();
    const n = r.draw(backend, w, h, sc.view(Math.max(i, 0) / FRAMES, w, h));
    const t1 = performance.now();
    const now = await frame();
    if (i >= 0) {
      work.push(t1 - t0);
      gaps.push(now - last);
      drawn = Math.max(drawn, n);
    }
    last = now;
  }
  // Second pass that waits for the graphics work, which the first pass does not see.
  const synced: number[] = [];
  for (let i = 0; i < 40; i++) {
    const t0 = performance.now();
    r.draw(backend, w, h, sc.view(i / 40, w, h));
    r.finish(backend);
    synced.push(performance.now() - t0);
    await frame();
  }
  const total = gaps.reduce((a, b) => a + b, 0);
  return {
    backend,
    size: `${w}x${h}`,
    scenario: sc.name,
    maxDrawn: drawn,
    workMs: stats(work),
    syncedMs: stats(synced),
    fps: +((1000 * gaps.length) / total).toFixed(1),
    lateFrames: gaps.filter((g) => g > 20).length,
  };
}

/** A picture of the current frame, to check that the renderer drew the scene. */
function snapshot(r: Renderer, backend: Backend, w: number, h: number) {
  const { w: ww, h: wh } = Renderer.world();
  r.draw(backend, w, h, viewAt(w, h, 1, ww / 2, wh / 2));
  return (backend === "vgpu" ? glCanvas : c2d).toDataURL("image/png");
}

export async function benchmark(
  r: Renderer,
  log: (s: string) => void,
  save: (name: string, data: string) => Promise<unknown>,
) {
  const stage = document.querySelector("#stage")!.getBoundingClientRect();
  const base = [Math.round(stage.width), Math.round(stage.height)];
  const results: unknown[] = [];
  const errors: string[] = [];

  // Idle frame rate, so dropped frames can be told apart from a slow display.
  const idle: number[] = [];
  let last = await frame();
  for (let i = 0; i < 120; i++) {
    const now = await frame();
    idle.push(now - last);
    last = now;
  }

  for (const shapes of [1000, 10000]) {
    r.setShapes(shapes);
    for (const dpr of [1, 2]) {
      const [w, h] = [base[0] * dpr, base[1] * dpr];
      for (const backend of ["skia", "vcpu", "vgpu"] as Backend[]) {
        try {
          for (const sc of scenarios()) {
            log(`${shapes} shapes, ${backend}, ${w}x${h}, ${sc.name}`);
            results.push({ shapes, ...(await run(r, backend, w, h, sc)) });
          }
          if (shapes === 1000 && dpr === 1) await save(`${backend}.png`, snapshot(r, backend, w, h));
        } catch (e) {
          errors.push(`${backend} ${w}x${h}: ${e}`);
        }
        const report = { userAgent: navigator.userAgent, devicePixelRatio, idleMs: stats(idle), results, errors };
        await save("results.json", JSON.stringify(report, null, 1));
      }
    }
  }
}
