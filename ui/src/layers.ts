// The layer list: layers, groups and objects, front first.

import { t } from "./i18n.ts";
import { css } from "./color";
import { button, h } from "./dom";
import { popup } from "./dialogs";
import type { Command, LayerRow } from "./types";

type Run = (command: Command) => void;

const SVG = "http://www.w3.org/2000/svg";
const ICONS: Record<string, string> = { layer: "▤", group: "▣", text: "T", image: "▨", combined: "◑", symbol: "◇", bitmap: "▦" };

function thumbnail(row: LayerRow, picture: (id: number) => HTMLCanvasElement | null): Element {
  if (row.outline && row.viewBox && row.color) {
    const svg = document.createElementNS(SVG, "svg");
    const [x, y, w, height] = row.viewBox;
    const size = Math.max(w, height, 1);
    svg.setAttribute("viewBox", `${x - (size - w) / 2} ${y - (size - height) / 2} ${size} ${size}`);
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", row.outline);
    // A line has no area to fill.
    const open = !row.outline.includes("Z");
    path.setAttribute("fill", open ? "none" : css(row.color));
    if (open) {
      path.setAttribute("stroke", css(row.color));
      path.setAttribute("stroke-width", String(size / 12));
    }
    svg.append(path);
    svg.classList.add("thumb");
    return svg;
  }
  if (row.depth === 0) {
    const canvas = picture(row.id);
    if (canvas) return canvas;
  }
  return h("span", { className: "thumb" }, ICONS[row.kind] ?? "◇");
}

export class Layers {
  private collapsed = new Set<number>();
  private rows: LayerRow[] = [];
  private element: HTMLElement;
  private run: Run;
  private picture: (id: number) => HTMLCanvasElement | null;

  constructor(element: HTMLElement, run: Run, picture: (id: number) => HTMLCanvasElement | null) {
    this.element = element;
    this.run = run;
    this.picture = picture;
  }

  /** What the buttons above the list act on: the selected rows, else the active layer. */
  private targets(): LayerRow[] {
    const selected = this.rows.filter((r) => r.selected);
    return selected.length ? selected : this.rows.filter((r) => r.active);
  }

  /** Moves what is picked one step or all the way, forward or back. */
  arrange(to: "front" | "forward" | "backward" | "back") {
    const picked = this.targets();
    if (!picked.length) return;
    // Several objects keep their order among themselves when moved together.
    if (picked.length > 1) this.run({ cmd: "arrange", to });
    else this.run({ cmd: "arrangeNode", id: picked[0].id, to });
  }

  duplicate() {
    const picked = this.targets();
    if (picked.length > 1) this.run({ cmd: "duplicate" });
    else if (picked.length) this.run({ cmd: "duplicateNode", id: picked[0].id });
  }

  mergeDown() {
    const picked = this.targets()[0];
    if (picked) this.run({ cmd: "mergeDown", id: picked.id });
  }

  /** A row's own menu. */
  private menu(row: LayerRow, x: number, y: number) {
    if (!row.selected) this.run({ cmd: "select", id: row.id, add: false });
    const layer = row.kind === "layer";
    const layers = this.rows.filter((r) => r.kind === "layer" && r.id !== row.parent && r.id !== row.id);
    popup(x, y, [
      [t("Bring to front"), () => this.run({ cmd: "arrangeNode", id: row.id, to: "front" })],
      [t("Move up"), () => this.run({ cmd: "arrangeNode", id: row.id, to: "forward" })],
      [t("Move down"), () => this.run({ cmd: "arrangeNode", id: row.id, to: "backward" })],
      [t("Send to back"), () => this.run({ cmd: "arrangeNode", id: row.id, to: "back" })],
      null,
      [t("Duplicate"), () => this.run({ cmd: "duplicateNode", id: row.id })],
      ...(layer ? ([[t("Merge down"), () => this.run({ cmd: "mergeDown", id: row.id })]] as [string, () => void][]) : []),
      [t("Show only this"), () => this.run({ cmd: "showOnly", id: row.id })],
      [t("Delete"), () => this.run({ cmd: "deleteNode", id: row.id })],
      // Objects can also be sent to another layer.
      ...(layer || !layers.length
        ? []
        : [null, ...layers.map((to) => [t("Move to {name}", { name: to.name }), () => this.run({ cmd: "moveToLayer", layer: to.id })] as [string, () => void])]),
    ]);
  }

  show(rows: LayerRow[]) {
    this.rows = rows;
    const hidden = new Set<number>();
    const list: HTMLElement[] = [];
    for (const row of rows) {
      if (row.parent !== null && (hidden.has(row.parent) || this.collapsed.has(row.parent))) {
        hidden.add(row.id);
        continue;
      }
      list.push(this.line(row));
    }
    this.element.replaceChildren(...list);
  }

  private line(row: LayerRow): HTMLElement {
    const container = row.kind === "layer" || row.kind === "group" || row.kind === "combined";
    const line = h("div", { className: "layer", draggable: true });
    line.classList.toggle("selected", row.selected);
    line.classList.toggle("active", row.active);
    line.style.paddingLeft = `${4 + row.depth * 14}px`;
    const toggle = button(container ? (this.collapsed.has(row.id) ? "▸" : "▾") : "", t("Open or close"), () => {
      if (!this.collapsed.delete(row.id)) this.collapsed.add(row.id);
      this.show(this.rows);
    });
    const eye = button(row.visible ? "●" : "○", t("Show or hide"), () =>
      this.run({ cmd: "setVisible", id: row.id, value: !row.visible }),
    );
    const lock = button(row.locked ? "🔒" : "·", t("Lock or unlock"), () =>
      this.run({ cmd: "setLocked", id: row.id, value: !row.locked }),
    );
    const name = h("span", { className: "name" }, row.name);
    name.ondblclick = () => {
      const input = h("input", { type: "text", value: row.name });
      const done = () => {
        if (input.value && input.value !== row.name) this.run({ cmd: "rename", id: row.id, name: input.value });
        else input.replaceWith(name);
      };
      input.onblur = done;
      input.onkeydown = (e) => {
        if (e.key === "Enter") input.blur();
        if (e.key === "Escape") {
          input.value = row.name;
          input.blur();
        }
      };
      name.replaceWith(input);
      input.select();
    };
    line.onclick = (e) => {
      if (e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement) return;
      this.run({ cmd: "select", id: row.id, add: e.shiftKey || e.metaKey || e.ctrlKey });
    };
    line.ondragstart = (e) => e.dataTransfer!.setData("text/flare-node", String(row.id));
    line.ondragover = (e) => {
      if (!e.dataTransfer!.types.includes("text/flare-node")) return;
      e.preventDefault();
      // A line shows where the dragged row will land.
      line.classList.add("drop-here");
    };
    line.ondragleave = () => line.classList.remove("drop-here");
    line.oncontextmenu = (e) => {
      e.preventDefault();
      this.menu(row, e.clientX, e.clientY);
    };
    line.ondrop = (e) => {
      e.preventDefault();
      e.stopPropagation();
      const id = Number(e.dataTransfer!.getData("text/flare-node"));
      const moved = this.rows.find((r) => r.id === id);
      if (!moved || id === row.id) return;
      // Onto a layer or group: inside, at the front. Onto an object: just in front of it.
      const inside = container && !(moved.kind === "layer" && moved.depth === 0 && row.depth === 0);
      const parent = inside ? row.id : row.parent;
      const index = inside ? this.rows.filter((r) => r.parent === row.id).length : row.index + 1;
      this.run({ cmd: "moveNode", id, parent, index });
    };
    line.append(eye, lock, toggle, thumbnail(row, this.picture), name);
    return line;
  }
}
