// The New from Template window: each design as it will look, in the colours and on the paper
// chosen.

import { t } from "./i18n.ts";
import { h, select } from "./dom";
import { PALETTES, template, TEMPLATES } from "./templates";

export type Picked = { kind: string; paper: string; palette: number };

export function pickTemplate(): Promise<Picked | null> {
  let kind = TEMPLATES[0][0];
  let palette = 0;
  const paper = select([["letter", t("Letter")], ["a4", t("A4")]], "letter", () => draw());
  const pictures = new Map(TEMPLATES.map(([id, name]) => [id, h("img", { alt: name })]));
  const cards = TEMPLATES.map(([id, name]) => {
    const card = h("button", { type: "button", className: "template", title: name }, pictures.get(id)!, h("span", {}, name));
    card.onclick = () => {
      kind = id;
      mark();
    };
    card.ondblclick = () => dialog.close("ok");
    return card;
  });
  const swatches = PALETTES.map(([ground, , first, second], i) => {
    const swatch = h("button", { type: "button", className: "swatches", title: t("Colours {number}", { number: i + 1 }) });
    swatch.style.background = `linear-gradient(135deg, ${ground} 0 34%, ${first} 34% 67%, ${second} 67%)`;
    swatch.onclick = () => {
      palette = i;
      draw();
    };
    return swatch;
  });
  const mark = () => {
    cards.forEach((c, i) => c.setAttribute("aria-pressed", String(TEMPLATES[i][0] === kind)));
    swatches.forEach((s, i) => s.setAttribute("aria-pressed", String(i === palette)));
  };
  const draw = () => {
    for (const [id, image] of pictures) image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(template(id, paper.value, palette))}`;
    mark();
  };
  const dialog = h(
    "dialog",
    { className: "templates" },
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, t("New from Template")),
      h("div", { className: "template-grid" }, ...cards),
      h(
        "div",
        { className: "row" },
        h("span", {}, t("Colours")),
        ...swatches,
        h("label", { className: "field" }, h("span", {}, t("Paper")), paper),
      ),
      h(
        "div",
        { className: "row end" },
        h("button", { value: "cancel", formNoValidate: true }, t("Cancel")),
        h("button", { value: "ok", className: "primary" }, t("Create")),
      ),
    ),
  );
  draw();
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(dialog.returnValue === "ok" ? { kind, paper: paper.value, palette } : null);
    });
  });
}
