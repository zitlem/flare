// Runs one script on a copy of a drawing, apart from everything else, so that a script that
// runs too long or uses too much memory can be stopped without harming the drawing.

import init, { Engine } from "./pkg/flare_wasm.js";

export type Job = { bytes: Uint8Array; selection: string; source: string };
export type Outcome = { report: string; bytes?: Uint8Array; selection?: string; failed?: string };

self.onmessage = async ({ data }: MessageEvent<Job>) => {
  try {
    await init();
    const engine = new Engine();
    engine.open_snapshot(1, data.bytes, data.selection);
    const report = engine.run_script(1, data.source);
    const outcome: Outcome = { report };
    if (!(JSON.parse(report) as { error: string | null }).error) {
      outcome.bytes = engine.snapshot(1);
      outcome.selection = engine.selected(1);
    }
    self.postMessage(outcome);
  } catch (error) {
    self.postMessage({ report: "", failed: String(error) } satisfies Outcome);
  }
};
