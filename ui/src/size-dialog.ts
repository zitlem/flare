// The dialog for a new drawing and for Canvas size: a size in any unit, and for an existing
// drawing the nine places it can be anchored.

import { h, select } from "./dom";
import { inUnit, NAMES, pixelsPer, type Unit } from "./units";

export type Size = {
  width: number;
  height: number;
  ppi: number;
  unit: Unit;
  anchor: [number, number];
  allPages: boolean;
};

export type Options = {
  title: string;
  confirm: string;
  width: number;
  height: number;
  ppi: number;
  unit: Unit;
  /** Shows the anchor grid. */
  anchored?: boolean;
  /** Offers to resize every page. */
  pages?: boolean;
};

const ROWS = ["top", "middle", "bottom"];
const COLUMNS = ["left", "center", "right"];
const pixels = (v: number) => Math.round(Math.min(100_000, Math.max(1, v)));

/** Resolves to the chosen size in pixels, or null when cancelled. */
export function sizeDialog(options: Options): Promise<Size | null> {
  let { unit, ppi } = options;
  // Unrounded, so that changing the unit back and forth does not creep.
  let width = options.width;
  let height = options.height;
  let anchor: [number, number] = [0.5, 0.5];

  const input = (value?: number) => h("input", { type: "number", step: "any", value: value ?? "" });
  const widthBox = input();
  const heightBox = input();
  const ppiBox = input(ppi);
  const result = h("p", { className: "message" });
  const only = h("input", { type: "checkbox", checked: true });

  const summary = () => {
    result.textContent = `${pixels(width)} × ${pixels(height)} pixels`;
  };
  const show = () => {
    widthBox.value = String(inUnit(width, unit, ppi));
    heightBox.value = String(inUnit(height, unit, ppi));
    summary();
  };
  const typed = (box: HTMLInputElement) => {
    const v = Number(box.value);
    return box.value !== "" && Number.isFinite(v) && v > 0 ? v * pixelsPer(unit, ppi) : null;
  };
  widthBox.addEventListener("input", () => {
    width = typed(widthBox) ?? width;
    summary();
  });
  heightBox.addEventListener("input", () => {
    height = typed(heightBox) ?? height;
    summary();
  });
  ppiBox.addEventListener("input", () => {
    const next = Number(ppiBox.value);
    if (!(next >= 1 && next <= 10_000)) return;
    // In a physical unit the typed size is meant, so the pixels follow.
    const scale = pixelsPer(unit, next) / pixelsPer(unit, ppi);
    width *= scale;
    height *= scale;
    ppi = next;
    summary();
  });
  const units = select(NAMES, unit, (value) => {
    unit = value as Unit;
    show();
  });

  const spots = ROWS.flatMap((row, y) =>
    COLUMNS.map((column, x) => {
      const spot = h("button", { type: "button", title: `Keep the ${row} ${column}` });
      spot.addEventListener("click", () => pick(x / 2, y / 2));
      return spot;
    }),
  );
  const pick = (x: number, y: number) => {
    anchor = [x, y];
    spots.forEach((s, i) => s.setAttribute("aria-pressed", String(i === y * 6 + x * 2)));
  };
  pick(...anchor);

  const field = (label: string, control: HTMLElement) =>
    h("label", { className: "field" }, h("span", {}, label), control);
  const dialog = h(
    "dialog",
    {},
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, options.title),
      field("Width", widthBox),
      field("Height", heightBox),
      field("Units", units),
      field("Pixels/inch", ppiBox),
      result,
      options.anchored &&
        h("div", { className: "field" }, h("span", {}, "Anchor"), h("div", { className: "anchor" }, ...spots)),
      options.pages && h("label", { className: "check" }, only, "Current page only"),
      h(
        "div",
        { className: "row end" },
        h("button", { value: "cancel", formNoValidate: true }, "Cancel"),
        h("button", { value: "ok", className: "primary" }, options.confirm),
      ),
    ),
  );
  dialog.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      dialog.close("ok");
    }
  });
  show();
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      if (dialog.returnValue !== "ok") return resolve(null);
      resolve({
        width: pixels(width), height: pixels(height), ppi, unit, anchor,
        allPages: Boolean(options.pages) && !only.checked,
      });
    });
  });
}
