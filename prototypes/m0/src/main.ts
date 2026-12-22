import { invoke } from "@tauri-apps/api/core";
import { benchmark } from "./bench";
import { Backend, Renderer, View, viewAt } from "./render";

const info = document.querySelector("#info")!;
const stage = document.querySelector<HTMLElement>("#stage")!;
const buttons = [...document.querySelectorAll<HTMLButtonElement>("[data-backend]")];

async function start() {
  const r = await Renderer.load(1000);

  if (await invoke<boolean>("bench_requested")) {
    await benchmark(
      r,
      (s) => (info.textContent = s),
      (name, data) => invoke("save_report", { name, data }),
    );
    await invoke("quit");
    return;
  }

  let backend: Backend = "vcpu";
  let view: View;
  let queued = false;

  const size = () => {
    const box = stage.getBoundingClientRect();
    return [Math.round(box.width * devicePixelRatio), Math.round(box.height * devicePixelRatio)];
  };
  const redraw = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      const [w, h] = size();
      const t0 = performance.now();
      const n = r.draw(backend, w, h, view);
      info.textContent = `${n} of 1000 shapes, ${(performance.now() - t0).toFixed(0)} ms, ${w}x${h}`;
    });
  };
  const fit = () => {
    const [w, h] = size();
    const world = Renderer.world();
    view = viewAt(w, h, 1, world.w / 2, world.h / 2);
    redraw();
  };
  const select = (next: Backend) => {
    backend = next;
    for (const b of buttons) b.setAttribute("aria-pressed", String(b.dataset.backend === next));
    redraw();
  };
  // Zooms about a point given in window coordinates.
  const zoom = (factor: number, x: number, y: number) => {
    const box = stage.getBoundingClientRect();
    const px = (x - box.left) * devicePixelRatio;
    const py = (y - box.top) * devicePixelRatio;
    const scale = Math.min(64, Math.max(0.02, view.scale * factor));
    const k = scale / view.scale;
    view = { scale, tx: px - (px - view.tx) * k, ty: py - (py - view.ty) * k };
    redraw();
  };

  stage.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      if (e.ctrlKey || e.metaKey) return zoom(Math.exp(-e.deltaY * 0.01), e.clientX, e.clientY);
      view.tx -= e.deltaX * devicePixelRatio;
      view.ty -= e.deltaY * devicePixelRatio;
      redraw();
    },
    { passive: false },
  );
  // Trackpad pinch in WebKit arrives as gesture events.
  let pinch = 1;
  for (const type of ["gesturestart", "gesturechange"]) {
    stage.addEventListener(type, (e) => {
      e.preventDefault();
      const g = e as Event & { scale: number; clientX: number; clientY: number };
      if (type === "gesturechange") zoom(g.scale / pinch, g.clientX, g.clientY);
      pinch = g.scale;
    });
  }
  stage.addEventListener("pointermove", (e) => {
    if (!(e.buttons & 1)) return;
    view.tx += e.movementX * devicePixelRatio;
    view.ty += e.movementY * devicePixelRatio;
    redraw();
  });
  addEventListener("resize", redraw);
  for (const b of buttons) b.addEventListener("click", () => select(b.dataset.backend as Backend));
  document.querySelector("#fit")!.addEventListener("click", fit);

  fit();
  select(backend);
}

start().catch((e) => {
  info.textContent = String(e);
  invoke("save_report", { name: "error.txt", data: String(e?.stack ?? e) });
});
