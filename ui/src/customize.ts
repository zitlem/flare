// The Customize section: recoloring what is selected, a family of shades at a time.

import { hex, parse } from "./color";
import { h } from "./dom";
import { t } from "./i18n.ts";
import type { Color, Command } from "./types";

/** Handy colors to start from, the last row being skin tones. */
const PICKS = [
  "#e53950", "#ff6fa8", "#b57bff", "#3f7fe0", "#35b7c9", "#4caf50", "#ffd23f", "#ff8a3d", "#8d5a34", "#333333", "#ffffff",
  "#ffdcc2", "#f1c3a0", "#d9a074", "#b57a50", "#8a5636", "#5c3826",
];

/** The color that clicking the drawing paints with, or null when not painting. */
export let painting: Color | null = null;
let brush: Color = parse("#ff6fa8")!;

export function stopPainting() {
  painting = null;
  for (const b of document.querySelectorAll("#paint-items")) b.setAttribute("aria-pressed", "false");
}

export function customize(colors: Color[], run: (command: Command) => void): HTMLElement {
  const swatch = (color: Color) => {
    const input = h("input", { type: "color", value: hex(color), title: t("Change this color everywhere in the piece") });
    input.addEventListener("change", () => run({ cmd: "recolor", from: color, to: parse(input.value, 255)! }));
    return input;
  };
  const own = h("input", { type: "color", value: hex(brush), title: t("Color to paint with") });
  const toggle = h("button", { id: "paint-items", textContent: t("Color items by clicking") });
  toggle.setAttribute("aria-pressed", String(painting !== null));
  const paintWith = (color: Color) => {
    brush = color;
    own.value = hex(color);
    painting = color;
    toggle.setAttribute("aria-pressed", "true");
  };
  toggle.onclick = () => (painting ? stopPainting() : paintWith(brush));
  own.addEventListener("input", () => paintWith(parse(own.value, 255)!));
  const picks = PICKS.map((value) => {
    const b = h("button", { className: "pick", title: value, onclick: () => paintWith(parse(value, 255)!) });
    b.style.background = value;
    return b;
  });
  return h(
    "section",
    { id: "customize" },
    h("h3", { "data-key": "customize" }, t("Customize")),
    h("div", { className: "row families" }, ...colors.map(swatch)),
    h("div", { className: "row" }, toggle, own),
    h("div", { className: "picks" }, ...picks),
    h(
      "div",
      { className: "row" },
      h("button", { textContent: t("Remove colors"), onclick: () => run({ cmd: "removeColors" }) }),
      h("button", { textContent: t("Reset colors"), onclick: () => run({ cmd: "resetColors" }) }),
    ),
  );
}
