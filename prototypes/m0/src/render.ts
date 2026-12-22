import init, { Bench } from "./pkg/flare_m0_wasm.js";

export type Backend = "skia" | "vcpu" | "vgpu";
export type View = { scale: number; tx: number; ty: number };

export const c2d = document.querySelector<HTMLCanvasElement>("#c2d")!;
export const glCanvas = document.querySelector<HTMLCanvasElement>("#gl")!;

export class Renderer {
  private ctx = c2d.getContext("2d", { alpha: false })!;
  private gpuReady = false;
  private gl: WebGL2RenderingContext | null = null;

  private constructor(private memory: WebAssembly.Memory, private bench: Bench) {}

  static async load(shapes: number) {
    const wasm = await init();
    return new Renderer(wasm.memory, new Bench(shapes));
  }

  setShapes(count: number) {
    const next = new Bench(count);
    if (this.gpuReady) next.init_gpu(glCanvas);
    this.bench.free();
    this.bench = next;
  }

  /** Draws one frame at `w` by `h` device pixels and returns the shapes drawn. */
  draw(backend: Backend, w: number, h: number, v: View): number {
    const canvas = backend === "vgpu" ? glCanvas : c2d;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    c2d.style.display = backend === "vgpu" ? "none" : "block";
    glCanvas.style.display = backend === "vgpu" ? "block" : "none";

    if (backend === "vgpu") {
      if (!this.gpuReady) {
        this.bench.init_gpu(glCanvas);
        this.gl = glCanvas.getContext("webgl2");
        this.gpuReady = true;
      }
      return this.bench.render_vello_gpu(w, h, v.scale, v.tx, v.ty);
    }
    const drawn =
      backend === "skia"
        ? this.bench.render_skia(w, h, v.scale, v.tx, v.ty)
        : this.bench.render_vello_cpu(w, h, v.scale, v.tx, v.ty);
    const ptr = backend === "skia" ? this.bench.skia_pixels() : this.bench.vello_cpu_pixels();
    // A fresh view each frame: growing the wasm memory detaches old ones.
    const bytes = new Uint8ClampedArray(this.memory.buffer as ArrayBuffer, ptr, w * h * 4);
    this.ctx.putImageData(new ImageData(bytes, w, h), 0, 0);
    return drawn;
  }

  /** Waits until the graphics work of the last frame has finished. */
  finish(backend: Backend) {
    const px = new Uint8Array(4);
    if (backend === "vgpu") this.gl!.readPixels(0, 0, 1, 1, this.gl!.RGBA, this.gl!.UNSIGNED_BYTE, px);
    else this.ctx.getImageData(0, 0, 1, 1);
  }

  static world() {
    return { w: Bench.world_width(), h: Bench.world_height() };
  }
}

/** The view that centres the world point (cx, cy) at a zoom relative to "fit". */
export function viewAt(w: number, h: number, zoom: number, cx: number, cy: number): View {
  const world = Renderer.world();
  const scale = Math.min(w / world.w, h / world.h) * zoom;
  return { scale, tx: w / 2 - cx * scale, ty: h / 2 - cy * scale };
}
