// The dialog for New drawing, Canvas size and Image size: a size in any unit, with the nine
// places a canvas can be anchored or the choice to keep an image's proportions.

import { t } from "./i18n.ts";
import { word } from "./words.ts";
import { h, select } from "./dom";
import { inUnit, NAMES, pixelsPer, type Unit } from "./units";
import { PRESETS, recentSizes, rememberSize } from "./sizes";

export type Size = {
  width: number;
  height: number;
  ppi: number;
  unit: Unit;
  anchor: [number, number];
  allPages: boolean;
  /** Degrees to turn the drawing by first. */
  rotate: number;
  /** The drawing is to print at the same size at the new pixels per inch. */
  keepPrint: boolean;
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
  /** Offers ready-made and recent sizes, and remembers what is chosen. */
  presets?: boolean;
  /** Starts from the size used last, rather than the one given. */
  fromLast?: boolean;
};

const LAST = "flare.lastSize";
const KEEP_PRINT = "flare.keepPrintSize";

const ROWS = ["top", "middle", "bottom"];
const COLUMNS = ["left", "center", "right"];
const pixels = (v: number) => Math.round(Math.min(100_000, Math.max(1, v)));

/** Resolves to the chosen size in pixels, or null when cancelled. */
export function sizeDialog(options: Options): Promise<Size | null> {
  const last = options.fromLast ? (JSON.parse(localStorage.getItem(LAST) ?? "null") as { width: number; height: number; ppi: number; unit: Unit } | null) : null;
  let ppi = last?.ppi ?? options.ppi;
  let unit: Unit | "%" = last?.unit ?? options.unit;
  // Unrounded, so that changing the unit back and forth does not creep.
  let width = last?.width ?? options.width;
  let height = last?.height ?? options.height;
  let anchor: [number, number] = [0.5, 0.5];

  const input = (value?: number) => h("input", { type: "number", step: "any", value: value ?? "" });
  const widthBox = input();
  const heightBox = input();
  const ppiBox = input(ppi);
  const result = h("p", { className: "message" });
  const only = h("input", { type: "checkbox", checked: true });
  const constrain = h("input", { type: "checkbox", checked: true });
  // Only a drawing that already exists has a printed size to keep.
  const offersKeep = Boolean(options.anchored || options.scaling);
  const keepPrint = h("input", { type: "checkbox", checked: localStorage.getItem(KEEP_PRINT) === "1" });
  keepPrint.addEventListener("change", () => localStorage.setItem(KEEP_PRINT, keepPrint.checked ? "1" : ""));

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
    // In pixels the numbers stay, unless the printed size is to be kept.
    const scale = offersKeep && keepPrint.checked && unit === "px" ? next / ppi : per(1, next) / per(1);
    width *= scale;
    height *= scale;
    ppi = next;
    if (scale !== 1 && unit === "px") show();
    else summary();
  });
  const choices: [string, string][] = options.scaling ? [...NAMES, ["%", t("Percent")]] : NAMES;
  const units = select(choices, unit, (value) => {
    unit = value as Unit | "%";
    show();
  });

  // Ready-made and recent sizes, each filling in the fields.
  const recent = options.presets ? recentSizes() : [];
  const sizes = [
    ...recent.map((s) => ({ ...s, label: `${inUnit(s.width, s.unit, s.ppi)} × ${inUnit(s.height, s.unit, s.ppi)} ${s.unit}` })),
    ...PRESETS.map((p) => ({
      width: p.width * pixelsPer(p.unit, p.ppi), height: p.height * pixelsPer(p.unit, p.ppi), unit: p.unit, ppi: p.ppi,
      label: `${p.name} (${p.width} × ${p.height} ${p.unit})`,
    })),
  ];
  const entry = (i: number) => h("option", { value: String(i), textContent: sizes[i].label });
  const preset = h("select", {}, h("option", { value: "", textContent: t("Custom") }));
  if (recent.length) preset.append(h("optgroup", { label: t("Recent") }, ...recent.map((_, i) => entry(i))));
  preset.append(h("optgroup", { label: t("Presets") }, ...PRESETS.map((_, i) => entry(recent.length + i))));
  preset.addEventListener("change", () => {
    const chosen = sizes[Number(preset.value)];
    if (preset.value === "" || !chosen) return;
    ({ width, height, ppi, unit } = chosen);
    units.value = unit;
    ppiBox.value = String(ppi);
    show();
  });
  /** Shows the entry of the list that is this size, either way up; a preset before a recent one. */
  const matching = () => {
    if (!options.presets) return;
    const same = (a: number, b: number) => Math.abs(a - b) < 1;
    const fits = (turned: boolean) => (s: (typeof sizes)[number]) =>
      s.ppi === ppi && same(turned ? s.height : s.width, width) && same(turned ? s.width : s.height, height);
    for (const turned of [false, true]) {
      let at = sizes.findIndex((s, i) => i >= recent.length && fits(turned)(s));
      if (at < 0) at = sizes.findIndex(fits(turned));
      if (at >= 0) return void (preset.value = String(at));
    }
    preset.value = "";
  };
  // Turns the page the other way up, or on its side.
  const swap = () => {
    [width, height] = [height, width];
    show();
    matching();
  };
  const rotate = select(
    [["0", t("No")], ["90", t("90° right")], ["270", t("90° left")], ["180", t("180°")]], "0", (value) => {
      // A quarter turn puts the page on its side, and taking it back stands it up again.
      const sideways = Number(value) % 180 !== 0;
      if (sideways !== turned) swap();
      turned = sideways;
    });
  let turned = false;
  // A size typed by hand is no longer the one in the list.
  for (const box of [widthBox, heightBox, ppiBox]) box.addEventListener("input", () => (preset.value = ""));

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
      options.presets && field(t("Preset"), preset),
      field(t("Width"), widthBox),
      field(t("Height"), heightBox),
      !options.scaling && h("button", { type: "button", textContent: t("⇄ Swap width and height"), onclick: swap }),
      field(t("Units"), units),
      field(t("Pixels/inch"), ppiBox),
      offersKeep && h("label", { className: "check" }, keepPrint, t("Keep the printed size")),
      result,
      options.anchored &&
        h("div", { className: "field" }, h("span", {}, t("Anchor")), h("div", { className: "anchor" }, ...spots)),
      options.anchored && field(t("Rotate drawing"), rotate),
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
  units.value = unit;
  matching();
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      if (dialog.returnValue !== "ok") return resolve(null);
      const chosenUnit = unit === "%" ? options.unit : unit;
      if (options.presets) {
        const used = { width: pixels(width), height: pixels(height), unit: chosenUnit, ppi };
        rememberSize(used);
        localStorage.setItem(LAST, JSON.stringify(used));
      }
      resolve({
        width: pixels(width), height: pixels(height), ppi, anchor,
        unit: chosenUnit,
        allPages: Boolean(options.pages) && !only.checked,
        rotate: Number(rotate.value),
        keepPrint: offersKeep && keepPrint.checked,
      });
    });
  });
}
