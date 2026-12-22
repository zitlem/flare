// The interface's side of the drawing worker. Only one frame is in flight at a time; requests
// made meanwhile collapse into one, so input never queues up behind slow frames.

import type { Frame, FromWorker, ToWorker } from "./protocol";

export class Drawing {
  private worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  private busy = false;
  private wanted = false;
  private frame: () => Frame;

  constructor(
    canvas: HTMLCanvasElement,
    frame: () => Frame,
    drawn: (objects: number, ms: number) => void,
    failed: (message: string) => void,
  ) {
    this.frame = frame;
    this.worker.onmessage = ({ data }: MessageEvent<FromWorker>) => {
      this.busy = false;
      if (data.type === "failed") return failed(data.message);
      drawn(data.objects, data.ms);
      if (this.wanted) this.redraw();
    };
    this.worker.onerror = (event) => failed(event.message);
    const offscreen = canvas.transferControlToOffscreen();
    this.worker.postMessage({ type: "init", canvas: offscreen } satisfies ToWorker, [offscreen]);
  }

  send(message: Exclude<ToWorker, { type: "init" | "render" }>) {
    this.worker.postMessage(message);
  }

  redraw() {
    this.wanted = true;
    if (this.busy) return;
    this.busy = true;
    requestAnimationFrame(() => {
      this.wanted = false;
      this.worker.postMessage(this.frame());
    });
  }
}
