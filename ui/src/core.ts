// The interface's side of the worker. Only one frame is drawn at a time; requests made
// meanwhile collapse into one, so input never queues up behind slow frames.

import type { FromWorker, Render, ToWorker } from "./protocol";

type Pending = { resolve: (value: unknown) => void; reject: (error: Error) => void };

export type Hooks = {
  frame: () => Render;
  drawn: (objects: number, ms: number) => void;
  state: (id: number, json: string) => void;
  failed: (message: string) => void;
};

export class Core {
  private worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  private pending = new Map<number, Pending>();
  private seq = 0;
  private busy = false;
  private wanted = false;
  private hooks: Hooks;

  constructor(canvas: HTMLCanvasElement, hooks: Hooks) {
    this.hooks = hooks;
    this.worker.onmessage = ({ data }: MessageEvent<FromWorker>) => this.receive(data);
    this.worker.onerror = (event) => hooks.failed(event.message);
    const offscreen = canvas.transferControlToOffscreen();
    this.worker.postMessage({ type: "init", canvas: offscreen } satisfies ToWorker, [offscreen]);
  }

  private receive(data: FromWorker) {
    if (data.type === "drawn") {
      this.busy = false;
      this.hooks.drawn(data.objects, data.ms);
      if (this.wanted) this.redraw();
    } else if (data.type === "reply") {
      const waiting = this.pending.get(data.seq);
      this.pending.delete(data.seq);
      if (data.error !== undefined) return waiting?.reject(new Error(data.error));
      if (data.state) this.hooks.state(data.state.id, data.state.json);
      waiting?.resolve(data.result);
    } else {
      this.busy = false;
      this.hooks.failed(data.message);
    }
  }

  /** Calls an engine method. With `state`, that document's panel state is sent back too. */
  call<T = void>(method: string, args: unknown[], state: number | null = null): Promise<T> {
    const seq = ++this.seq;
    this.worker.postMessage({ type: "call", seq, method, args, state } satisfies ToWorker);
    return new Promise<T>((resolve, reject) => {
      this.pending.set(seq, { resolve: resolve as (v: unknown) => void, reject });
    });
  }

  redraw() {
    this.wanted = true;
    if (this.busy) return;
    this.busy = true;
    requestAnimationFrame(() => {
      this.wanted = false;
      this.worker.postMessage({ type: "render", frame: this.hooks.frame() } satisfies ToWorker);
    });
  }
}
