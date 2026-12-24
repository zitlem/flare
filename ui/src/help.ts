// The help window and the box that finds any tool or menu item by name.

import { t } from "./i18n.ts";
import { h } from "./dom.ts";

export type Entry = { name: string; where: string; keys: string; run: () => void };

/** Those of the entries that have every typed word in their name or menu. */
export function matching<T extends { name: string; where: string }>(entries: T[], typed: string): T[] {
  const words = typed.toLowerCase().split(/\s+/).filter(Boolean);
  const hits = entries.filter((e) => words.every((w) => `${e.name} ${e.where}`.toLowerCase().includes(w)));
  // A name that starts as typed comes first.
  const first = (e: T) => (e.name.toLowerCase().startsWith(words.join(" ")) ? 0 : 1);
  return hits.sort((a, b) => first(a) - first(b));
}

export function findTool(entries: Entry[]) {
  if (document.querySelector("dialog.finder")) return;
  let chosen = 0;
  let shown: Entry[] = [];
  const box = h("input", { type: "text", placeholder: t("Type what you want to do") });
  const list = h("div", { className: "found" });
  const pick = (entry: Entry) => {
    dialog.close();
    entry.run();
  };
  const show = () => {
    shown = matching(entries, box.value);
    chosen = Math.max(0, Math.min(chosen, shown.length - 1));
    list.replaceChildren(
      ...shown.map((entry, i) => {
        const row = h(
          "button",
          { type: "button", onclick: () => pick(entry) },
          h("span", {}, entry.name),
          h("small", {}, [entry.where, entry.keys].filter(Boolean).join("  ")),
        );
        row.setAttribute("aria-selected", String(i === chosen));
        return row;
      }),
    );
    if (!shown.length) list.replaceChildren(h("p", { className: "message" }, t("Nothing found.")));
    list.children[chosen]?.scrollIntoView({ block: "nearest" });
  };
  const close = h("button", { type: "button", textContent: "×", title: t("Close"), onclick: () => dialog.close() });
  const dialog = h("dialog", { className: "finder" }, h("div", { className: "row" }, box, close), list);
  box.addEventListener("input", () => {
    chosen = 0;
    show();
  });
  box.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      chosen += e.key === "ArrowDown" ? 1 : -1;
      show();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (shown[chosen]) pick(shown[chosen]);
    }
  });
  // A click outside closes it.
  dialog.addEventListener("click", (e) => e.target === dialog && dialog.close());
  dialog.addEventListener("close", () => dialog.remove());
  show();
  document.body.append(dialog);
  dialog.showModal();
}

/** Short answers to "how do I", by subject. */
const TOPICS: [string, string[]][] = [
  [t("Finding things"), [t("Press Ctrl or Cmd with / to search every tool and menu item by name.")]],
  [t("Selecting and moving"), [
    t("The pointer tool (V) selects and moves. Hold Shift to select several, or drag a box around them."),
    t("Drag a corner to resize. Tick Lock proportions to keep the shape."),
  ]],
  [t("Shapes, points and text"), [
    t("Pick a shape tool and drag on the canvas."),
    t("Edit points (A) reshapes a shape. Modify has Convert to Path for text."),
  ]],
  [t("Clipart and pictures"), [
    t("Press Download clipart in the Library panel once. Click a piece, or drag it onto the canvas."),
    t("Hold a piece to choose another view of it."),
  ]],
  [t("Sticker sheets"), [
    t("Canvas > Sticker Sheet makes boxes. Drop pictures into them, or select the sheet and click clipart."),
    t("Right-click a box to delete its picture or to remove the box."),
  ]],
  [t("Layers"), [t("In the Layers panel, use the arrows to reorder. Right-click a row for more.")]],
  [t("Saving and exporting"), [t("Save keeps everything editable. Save As also makes a finished picture, PDF or SVG.")]],
];

export function showHelp() {
  const dialog = h(
    "dialog",
    { className: "help" },
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, t("Flare Help")),
      h("div", { className: "topics" }, ...TOPICS.flatMap(([title, lines]) => [h("h4", {}, title), ...lines.map((line) => h("p", {}, line))])),
      h("div", { className: "row end" }, h("button", { className: "primary" }, t("Close"))),
    ),
  );
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}
