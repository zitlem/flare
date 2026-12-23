// The dialog for New drawing, Canvas size and Image size: a size in any unit, with the nine
// places a canvas can be anchored or the choice to keep an image's proportions.

import { t } from "./i18n.ts";
import { word } from "./words.ts";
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
  /** Offers percentages and keeping the proportions. */
  scaling?: boolean;
  /** Offers to change every page. */
  pages?: boolean;
};

const ROWS = ["top", "middle", "bottom"];
const COLUMNS = ["left", "center", "right"];
const pixels = (v: number) => Math.round(Math.min(100_000, Math.max(1, v)));

/** Resolves to the chosen size in pixels, or null when cancelled. */
export function sizeDialog(options: Options): Promise<Size | null> {
  let { ppi } = options;
  let unit: Unit | "%" = options.unit;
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
  const constrain = h("input", { type: "checkbox", checked: true });

  /** Pixels in one of the unit, for a side that was `whole` pixels. */
  const per = (whole: number, at = ppi) => (unit === "%" ? whole / 100 : pixelsPer(unit, at));
  const shown = (value: number, whole: number) =>
    String(unit === "%" ? Math.round((value / whole) * 10_000) / 100 : inUnit(value, unit, ppi));
  const summary = () => {
    result.textContent = t("{width} × {height} pixels", { width: pixels(width), height: pixels(height) });
  };
  const show = () => {
    widthBox.value = shown(width, options.width);
    heightBox.value = shown(height, options.height);
    summary();
  };
  const typed = (box: HTMLInputElement, whole: number) => {
    const v = Number(box.value);
    return box.value !== "" && Number.isFinite(v) && v > 0 ? v * per(whole) : null;
  };
  const keeps = () => Boolean(options.scaling) && constrain.checked;
  widthBox.addEventListener("input", () => {
    width = typed(widthBox, options.width) ?? width;
    if (keeps()) {
      height = (width * options.height) / options.width;
      heightBox.value = shown(height, options.height);
    }
    summary();
  });
  heightBox.addEventListener("input", () => {
    height = typed(heightBox, options.height) ?? height;
    if (keeps()) {
      width = (height * options.width) / options.height;
      widthBox.value = shown(width, options.width);
    }
    summary();
  });
  constrain.addEventListener("change", () => {
    if (!constrain.checked) return;
    height = (width * options.height) / options.width;
    show();
  });
  ppiBox.addEventListener("input", () => {
    const next = Number(ppiBox.value);
    if (!(next >= 1 && next <= 10_000)) return;
    // In a physical unit the typed size is meant, so the pixels follow.
    const scale = per(1, next) / per(1);
    width *= scale;
    height *= scale;
    ppi = next;
    summary();
  });
  const choices: [string, string][] = options.scaling ? [...NAMES, ["%", t("Percent")]] : NAMES;
  const units = select(choices, unit, (value) => {
    unit = value as Unit | "%";
    show();
  });

  const spots = ROWS.flatMap((row, y) =>
    COLUMNS.map((column, x) => {
      const spot = h("button", { type: "button", title: t("Keep the {row} {column}", { row: word(row), column: word(column) }) });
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
      field(t("Width"), widthBox),
      field(t("Height"), heightBox),
      field(t("Units"), units),
      field(t("Pixels/inch"), ppiBox),
      result,
      options.anchored &&
        h("div", { className: "field" }, h("span", {}, t("Anchor")), h("div", { className: "anchor" }, ...spots)),
      options.scaling && h("label", { className: "check" }, constrain, t("Constrain proportions")),
      options.pages && h("label", { className: "check" }, only, t("Current page only")),
      h(
        "div",
        { className: "row end" },
        h("button", { value: "cancel", formNoValidate: true }, t("Cancel")),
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
        width: pixels(width), height: pixels(height), ppi, anchor,
        unit: unit === "%" ? options.unit : unit,
        allPages: Boolean(options.pages) && !only.checked,
      });
    });
  });
}
