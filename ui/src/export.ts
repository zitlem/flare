// The export dialog: settings, and one, two or four views of the result with their file sizes.
// The view that is selected is the one exported.

import { t } from "./i18n.ts";
import { hex, parse } from "./color";
import { h, select } from "./dom";
import type { Optimize } from "./types";

export type Exported = { options: Optimize; scale: number; bytes: Uint8Array };

type Make = (options: Optimize, scale: number) => Promise<Uint8Array>;

export const defaults = (): Optimize => ({
  format: "png",
  quality: 90,
  colors: 256,
  dither: 1,
  transparency: "alpha",
  matte: [255, 255, 255, 255],
});

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export const extensionOf = (format: string) => (format === "png8" || format === "apng" ? "png" : format === "agif" ? "gif" : format);

/** What the four views start as, beside the first. */
const PRESETS: Partial<Optimize>[] = [
  {},
  { format: "png8", colors: 256 },
  { format: "jpg", quality: 80 },
  { format: "gif", colors: 128 },
];

type Pane = {
  options: Optimize;
  box: HTMLElement;
  canvas: HTMLCanvasElement;
  size: HTMLElement;
  latest: Exported | null;
  turn: number;
};

export type Slices = {
  names: string[];
  /** The settings stored with a slice. */
  stored: (index: number) => Optimize | null;
  /** Stores or clears a slice's settings. */
  store: (index: number, options: Optimize | null) => void;
  /** Which slice the views show. */
  show: (index: number) => void;
};

export function askExport(
  formats: [string, string][],
  make: Make,
  initial: Optimize = defaults(),
  slices?: Slices,
): Promise<Exported | null> {
  const scale = h("input", { type: "number", value: "1", min: "0.1", max: "10", step: "any" });
  const views = h("div", { className: "views" });
  const controls = h("div", {});
  const panes: Pane[] = [];
  let selected = 0;

  const scaleNow = () => Math.min(10, Math.max(0.1, Number(scale.value) || 1));

  async function update(pane: Pane) {
    const options = { ...pane.options };
    // SVG has no pixels to multiply.
    const k = ["svg", "pdf"].includes(options.format) ? 1 : scaleNow();
    const mine = ++pane.turn;
    pane.size.textContent = "…";
    pane.latest = null;
    const name = formats.find(([f]) => f === options.format)?.[1] ?? options.format;
    try {
      const bytes = await make(options, k);
      if (mine !== pane.turn) return;
      pane.latest = { options, scale: k, bytes };
      pane.size.textContent = `${name} · ${fileSize(bytes.length)}`;
      pane.canvas.hidden = ["svg", "pdf", "psd"].includes(options.format);
      if (pane.canvas.hidden) return;
      const picture = await createImageBitmap(new Blob([bytes as BlobPart]));
      if (mine !== pane.turn) return;
      pane.canvas.width = picture.width;
      pane.canvas.height = picture.height;
      pane.canvas.getContext("2d")!.drawImage(picture, 0, 0);
      pane.size.textContent += ` · ${picture.width} × ${picture.height}`;
    } catch (error) {
      if (mine === pane.turn) pane.size.textContent = String(error);
    }
  }

  const field = (label: string, input: Node) => h("label", { className: "field" }, h("span", {}, label), input);

  function showControls() {
    const pane = panes[selected];
    const o = pane.options;
    const set = (change: Partial<Optimize>) => {
      Object.assign(pane.options, change);
      showControls();
      void update(pane);
    };
    const number = (value: number, min: number, max: number, apply: (v: number) => void) => {
      const input = h("input", { type: "number", value: String(value), min: String(min), max: String(max) });
      input.addEventListener("change", () => apply(Math.min(max, Math.max(min, Math.round(Number(input.value) || min)))));
      return input;
    };
    const palette = ["png8", "gif", "agif"].includes(o.format);
    const matte = h("input", { type: "color", value: hex(o.matte) });
    matte.addEventListener("change", () => set({ matte: parse(matte.value, 255)! }));
    const loop = h("input", { type: "checkbox", checked: !o.once });
    loop.addEventListener("change", () => set({ once: !loop.checked }));
    const transparency: [string, string][] = [["none", t("None (use matte)")], ["index", t("On or off")], ["alpha", t("Partial")]];
    const children: (Node | false)[] = [
      field(t("Format"), select(formats, o.format, (format) => set({ format }))),
      o.format === "jpg" && field(t("JPEG quality"), number(o.quality, 1, 100, (quality) => set({ quality }))),
      palette && field(t("Colors"), number(o.colors, 2, 256, (colors) => set({ colors }))),
      palette && field(t("Dither %"), number(Math.round(o.dither * 100), 0, 100, (v) => set({ dither: v / 100 }))),
      (palette || o.format === "png" || o.format === "webp") &&
        field(
          t("Transparency"),
          select(
            o.format === "gif" || o.format === "agif" ? transparency.slice(0, 2) : transparency,
            o.transparency === "alpha" && (o.format === "gif" || o.format === "agif") ? "index" : o.transparency,
            (v) => set({ transparency: v as Optimize["transparency"] }),
          ),
        ),
      !["svg", "pdf", "psd", "apng"].includes(o.format) && field(t("Matte"), matte),
      ["agif", "apng"].includes(o.format) && field(t("Loop"), loop),
    ];
    controls.replaceChildren(...(children.filter(Boolean) as Node[]));
  }

  function choose(index: number) {
    selected = index;
    panes.forEach((p, i) => p.box.setAttribute("aria-selected", String(i === index)));
    showControls();
  }

  function setViews(count: number) {
    while (panes.length < count) {
      const canvas = h("canvas", { className: "preview" });
      const size = h("span", {}, "…");
      const box = h("div", { className: "pane" }, canvas, size);
      const index = panes.length;
      box.addEventListener("click", () => choose(index));
      const options = { ...initial, ...PRESETS[index] };
      // Offer only formats this export allows.
      if (!formats.some(([f]) => f === options.format)) options.format = initial.format;
      panes.push({ options, box, canvas, size, latest: null, turn: 0 });
      void update(panes[index]);
    }
    views.replaceChildren(...panes.slice(0, count).map((p) => p.box));
    views.dataset.count = String(count);
    choose(Math.min(selected, count - 1));
  }

  scale.addEventListener("change", () => panes.forEach((p) => void update(p)));

  const sliceControls: Node[] = [];
  if (slices) {
    let index = 0;
    const note = h("span", {});
    const describe = () => (note.textContent = slices.stored(index) ? t("This slice has its own settings.") : "");
    const which = select(
      slices.names.map((n, i) => [String(i), n] as [string, string]),
      "0",
      (value) => {
        index = Number(value);
        slices.show(index);
        const stored = slices.stored(index);
        if (stored) Object.assign(panes[selected].options, stored);
        describe();
        showControls();
        panes.forEach((p) => void update(p));
      },
    );
    const keep = h("button", { type: "button", textContent: t("Keep for this slice") });
    keep.onclick = () => {
      slices.store(index, { ...panes[selected].options });
      note.textContent = t("This slice has its own settings.");
    };
    const clear = h("button", { type: "button", textContent: t("Clear") });
    clear.onclick = () => {
      slices.store(index, null);
      note.textContent = "";
    };
    describe();
    sliceControls.push(field(t("Slice"), which), h("div", { className: "row" }, keep, clear), note);
  }

  const count = select(
    [["1", t("1 view")], ["2", t("2 views")], ["4", t("4 views")]],
    "1",
    (value) => setViews(Number(value)),
  );
  const dialog = h(
    "dialog",
    { className: "export" },
    h(
      "form",
      { method: "dialog" },
      h("div", { className: "row" }, h("h3", {}, t("Export")), count),
      views,
      ...sliceControls,
      controls,
      field(t("Scale"), scale),
      h(
        "div",
        { className: "row end" },
        h("button", { value: "cancel", formNoValidate: true }, t("Cancel")),
        h("button", { value: "ok", className: "primary" }, t("Export…")),
      ),
    ),
  );
  if (slices) slices.show(0);
  setViews(1);
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(dialog.returnValue === "ok" ? panes[selected].latest : null);
    });
  });
}
