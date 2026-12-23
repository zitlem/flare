// The Library panel: clipart to click or drag onto the drawing.

import { ART, keepArt, savedArt, svgOf } from "./clipart.ts";
import { popup } from "./dialogs";
import { h } from "./dom";
import { t } from "./i18n.ts";

/** `at` is where it was dropped in the window; without it, the middle of the view. */
type Place = (svg: string, name: string, at?: { x: number; y: number }) => void;

export function setUpLibrary(list: HTMLElement, stage: HTMLElement, place: Place) {
  function item(name: string, svg: string, remove?: () => void) {
    const picture = h("img", { src: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`, alt: name, draggable: false });
    const button = h("button", { className: "art", title: name }, picture);
    // Pointer events rather than drag and drop, which the Windows web view keeps for files.
    button.addEventListener("pointerdown", (down) => {
      if (down.button !== 0) return;
      button.setPointerCapture(down.pointerId);
      button.addEventListener(
        "pointerup",
        (up) => {
          const over = document.elementFromPoint(up.clientX, up.clientY);
          if (over && button.contains(over)) place(svg, name);
          else if (over && stage.contains(over)) place(svg, name, { x: up.clientX, y: up.clientY });
        },
        { once: true },
      );
    });
    if (remove) {
      button.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        popup(e.clientX, e.clientY, [[t("Remove from library"), remove]]);
      });
    }
    return button;
  }

  function show() {
    const mine = savedArt();
    list.replaceChildren(
      ...mine.map((art, i) =>
        item(art.name, art.svg, () => {
          keepArt(mine.filter((_, j) => j !== i));
          show();
        }),
      ),
      ...ART.map((art) => item(t(art.name), svgOf(art))),
    );
  }
  show();
  /** Adds a piece of the person's own. */
  return (name: string, svg: string) => {
    keepArt([{ name, svg }, ...savedArt()]);
    show();
  };
}
