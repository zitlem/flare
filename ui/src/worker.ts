// Runs the engine off the interface thread. Messages are handled in the order they are sent.

import init, { Engine } from "./pkg/flare_wasm.js";
import type { FromWorker, ToWorker } from "./protocol";

const post = (message: FromWorker, transfer: Transferable[] = []) => self.postMessage(message, { transfer });

let canvas: OffscreenCanvas;
let context: OffscreenCanvasRenderingContext2D;

const loaded = init().then((wasm) => ({ memory: wasm.memory, engine: new Engine() }));

function handle({ memory, engine }: Awaited<typeof loaded>, message: ToWorker) {
  if (message.type === "init") {
    canvas = message.canvas;
    context = canvas.getContext("2d", { alpha: false })!;
  } else if (message.type === "render") {
    const start = performance.now();
    const f = message.frame;
    if (canvas.width !== f.width || canvas.height !== f.height) {
      canvas.width = f.width;
      canvas.height = f.height;
    }
    const objects = engine.render(f.id, f.scale, f.tx, f.ty, f.width, f.height, f.ratio, f.dark, f.pixelPreview);
    // A fresh array each frame: growing the module's memory detaches older ones.
    const pixels = new Uint8ClampedArray(memory.buffer as ArrayBuffer, engine.pixels_ptr(), f.width * f.height * 4);
    context.putImageData(new ImageData(pixels, f.width, f.height), 0, 0);
    post({ type: "drawn", objects, ms: performance.now() - start });
  } else {
    const { seq, method, args, state } = message;
    try {
      const call = (engine as unknown as Record<string, (...a: unknown[]) => unknown>)[method];
      const result = call.apply(engine, args);
      post({ type: "reply", seq, result, state: state === null ? undefined : { id: state, json: engine.state(state) } });
    } catch (error) {
      post({ type: "reply", seq, error: String(error) });
    }
  }
}

self.onmessage = (event: MessageEvent<ToWorker>) => {
  loaded
    .then((state) => handle(state, event.data))
    .catch((error) => post({ type: "failed", message: String(error) }));
};
