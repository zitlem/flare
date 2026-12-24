// The Sticker Sheet window: where the placeholders go, how many and how large, with a
// picture of the result as it is typed.

import { t } from "./i18n.ts";
import { h, select } from "./dom";
import { inUnit, pixelsPer, type Unit } from "./units";
import type { SheetLayout } from "./types";

export type SheetChoice = {
  layout: SheetLayout;
  area: "page" | "keep" | "draw" | "selection";
  /** A new page size in pixels at 300 to an inch, or none. */
  paper: [number, number] | null;
};

const PAPERS: Record<string, [number, number]> = { letter: [2550, 3300], a4: [2480, 3508], photo: [1200, 1800] };
const STORE = "flare.stickerSheet";

/** The boxes in an area, as the engine works them out. */
export function cells(layout: SheetLayout, width: number, height: number): [number, number, number, number][] {
  const margin = Math.max(0, layout.margin);
  const gap = Math.max(0, layout.gap);
  const bySize = layout.cellWidth >= 1 && layout.cellHeight >= 1;
  const count = (room: number, each: number) => Math.min(30, Math.max(0, Math.floor((room + gap) / (each + gap) + 1e-9)));
  const columns = bySize ? count(width - 2 * margin, layout.cellWidth) : Math.min(30, Math.max(1, layout.columns));
  const rows = bySize ? count(height - 2 * margin, layout.cellHeight) : Math.min(30, Math.max(1, layout.rows));
  if (!columns || !rows) return [];
  const w = bySize ? layout.cellWidth : (width - 2 * margin - gap * (columns - 1)) / columns;
  const h_ = bySize ? layout.cellHeight : (height - 2 * margin - gap * (rows - 1)) / rows;
  if (w < 1 || h_ < 1) return [];
  const left = (width - w * columns - gap * (columns - 1)) / 2;
  const top = (height - h_ * rows - gap * (rows - 1)) / 2;
  const found: [number, number, number, number][] = [];
  for (let row = 0; row < rows; row++) {
    for (let column = 0; column < columns; column++) found.push([left + column * (w + gap), top + row * (h_ + gap), w, h_]);
  }
  return found;
}

export type SheetOptions = {
  width: number;
  height: number;
  ppi: number;
  unit: Unit;
  /** The selected sheet, which is then changed. */
  editing: { width: number; height: number; layout: SheetLayout } | null;
  /** The box of another selected object, which the sheet can fill. */
  selection: { width: number; height: number } | null;
};

export function sheetDialog(options: SheetOptions): Promise<SheetChoice | null> {
  const { unit, editing } = options;
  let ppi = options.ppi;
  const saved = JSON.parse(localStorage.getItem(STORE) ?? "null") as { layout?: SheetLayout } | null;
  const start: SheetLayout = editing?.layout ?? saved?.layout ?? {
    columns: 3, rows: 4, margin: Math.round(ppi / 4), gap: Math.round(ppi / 8), shape: "rounded", cellWidth: 0, cellHeight: 0,
  };
  const shown = (px: number) => String(inUnit(px, unit, ppi));
  const number = (value: string) => h("input", { type: "number", step: "any", min: "0", value });
  const px = (box: HTMLInputElement) => (Number(box.value) || 0) * pixelsPer(unit, ppi);

  const areas: [string, string][] = editing
    ? [["keep", t("Where it is")], ["page", t("Whole page")], ["draw", t("Draw an area")]]
    : [["page", t("Whole page")], ["draw", t("Draw an area")]];
  if (!editing && options.selection) areas.push(["selection", t("Selected box")]);
  const area = select(areas, areas[0][0], () => update());
  const paper = select(
    [["", t("Current page")], ["letter", t("Letter")], ["a4", t("A4")], ["photo", t("Photo 4 × 6")]], "", (value) => {
      ppi = value ? 300 : options.ppi;
      update();
    });
  const mode = select([["count", t("By count")], ["size", t("By size")]], start.cellWidth >= 1 ? "size" : "count", () => update());
  const columns = number(String(start.columns || 3));
  const rows = number(String(start.rows || 4));
  const cellWidth = number(shown(start.cellWidth || ppi * 2));
  const cellHeight = number(shown(start.cellHeight || ppi * 2));
  const shape = select([["rectangle", t("Square corners")], ["rounded", t("Rounded")], ["circle", t("Circle")]], start.shape, () => update());
  const margin = number(shown(start.margin));
  const gap = number(shown(start.gap));
  const presets: Record<string, [number, number] | "round"> = { large: [2, 3], medium: [3, 4], small: [4, 6], round: "round" };
  const preset = select(
    [["", t("Custom")], ["large", t("2 × 3 large")], ["medium", t("3 × 4 medium")], ["small", t("4 × 6 small")], ["round", t("2 inch circles")]], "",
    (value) => {
      const chosen = presets[value];
      if (!chosen) return;
      if (chosen === "round") {
        mode.value = "size";
        shape.value = "circle";
        cellWidth.value = cellHeight.value = shown(ppi * 2);
      } else {
        mode.value = "count";
        [columns.value, rows.value] = chosen.map(String);
      }
      update();
    });

  const picture = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  picture.setAttribute("class", "sheet-preview");
  const said = h("p", { className: "message" });
  const field = (label: string, control: HTMLElement) => h("label", { className: "field" }, h("span", {}, label), control);
  const byCount = [field(t("Columns"), columns), field(t("Rows"), rows)];
  const bySize = [field(t("Box width"), cellWidth), field(t("Box height"), cellHeight)];

  const layout = (): SheetLayout => {
    const sized = mode.value === "size";
    return {
      columns: Math.round(Number(columns.value) || 1), rows: Math.round(Number(rows.value) || 1),
      margin: px(margin), gap: px(gap), shape: shape.value as SheetLayout["shape"],
      cellWidth: sized ? px(cellWidth) : 0, cellHeight: sized ? px(cellHeight) : 0,
    };
  };
  const size = (): [number, number] => {
    if (area.value === "keep" && editing) return [editing.width, editing.height];
    if (area.value === "selection" && options.selection) return [options.selection.width, options.selection.height];
    return PAPERS[paper.value] ?? [options.width, options.height];
  };
  const ok = h("button", { value: "ok", className: "primary" }, t("OK"));
  function update() {
    byCount.forEach((e) => (e.hidden = mode.value === "size"));
    bySize.forEach((e) => (e.hidden = mode.value !== "size"));
    const [width, height] = size();
    const found = cells(layout(), width, height);
    picture.setAttribute("viewBox", `0 0 ${width} ${height}`);
    picture.replaceChildren(...found.map(([x, y, w, h_]) => {
      const box = document.createElementNS("http://www.w3.org/2000/svg", "rect");
      const round = shape.value === "circle" ? [w / 2, h_ / 2] : shape.value === "rounded" ? [Math.min(w, h_) * 0.12, Math.min(w, h_) * 0.12] : [0, 0];
      for (const [name, value] of Object.entries({ x, y, width: w, height: h_, rx: round[0], ry: round[1] })) box.setAttribute(name, String(value));
      return box;
    }));
    // An area still to be drawn has no size to count in.
    const drawn = area.value === "draw";
    said.textContent = drawn
      ? t("Drag on the canvas after pressing OK.")
      : found.length
        ? t("{count} boxes, {width} × {height} {unit}", { count: found.length, width: shown(found[0][2]), height: shown(found[0][3]), unit })
        : t("Nothing fits. Make the boxes smaller.");
    ok.disabled = !drawn && !found.length;
  }

  const dialog = h(
    "dialog",
    {},
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, t("Sticker Sheet")),
      field(t("Area"), area),
      !editing && field(t("Paper"), paper),
      field(t("Preset"), preset),
      field(t("Layout"), mode),
      ...byCount,
      ...bySize,
      field(t("Shape"), shape),
      field(t("Margin"), margin),
      field(t("Gap"), gap),
      picture,
      said,
      h("div", { className: "row end" }, h("button", { value: "cancel", formNoValidate: true }, t("Cancel")), ok),
    ),
  );
  dialog.addEventListener("input", () => update());
  update();
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      if (dialog.returnValue !== "ok") return resolve(null);
      localStorage.setItem(STORE, JSON.stringify({ layout: layout() }));
      resolve({ layout: layout(), area: area.value as SheetChoice["area"], paper: (!editing && PAPERS[paper.value]) || null });
    });
  });
}
