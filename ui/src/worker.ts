// Draws off the interface thread. Messages are handled in the order they are sent.

import init, { Engine } from "./pkg/flare_wasm.js";
import type { FromWorker, ToWorker } from "./protocol";

const post = (message: FromWorker) => self.postMessage(message);

let canvas: OffscreenCanvas;
let context: OffscreenCanvasRenderingContext2D;

const loaded = init().then((wasm) => ({ memory: wasm.memory, engine: new Engine() }));

function handle({ memory, engine }: Awaited<typeof loaded>, message: ToWorker) {
  switch (message.type) {
    case "init":
      canvas = message.canvas;
      context = canvas.getContext("2d", { alpha: false })!;
      break;
    case "open":
      engine.open(message.id, message.width, message.height, message.sampleObjects);
      break;
    case "close":
      engine.close(message.id);
      break;
    case "render": {
      const start = performance.now();
      const { width, height } = message;
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      const objects = engine.render(message.id, message.scale, message.tx, message.ty, width, height);
      // A fresh array each frame: growing the module's memory detaches older ones.
      const pixels = new Uint8ClampedArray(memory.buffer as ArrayBuffer, engine.pixels_ptr(), width * height * 4);
      context.putImageData(new ImageData(pixels, width, height), 0, 0);
      post({ type: "drawn", objects, ms: performance.now() - start });
    }
  }
}

self.onmessage = (event: MessageEvent<ToWorker>) => {
  loaded
    .then((state) => handle(state, event.data))
    .catch((error) => post({ type: "failed", message: String(error) }));
};
