// The strip of frames under the canvas, there while a page has more than one.

import { h } from "./dom";
import { t } from "./i18n.ts";

export type Frames = { current: number; delays: number[]; onion: boolean; playing: boolean };

export type Actions = {
  go: (index: number) => void;
  move: (from: number, to: number) => void;
  add: () => void;
  remove: () => void;
  delay: (ms: number) => void;
  delayAll: (ms: number) => void;
  onion: (on: boolean) => void;
  play: () => void;
};

export function timeline(root: HTMLElement, actions: Actions) {
  /** The small pictures, by place; kept between redraws so that they do not flicker. */
  let pictures: HTMLImageElement[] = [];

  function show(frames: Frames) {
    const count = frames.delays.length;
    root.hidden = count < 2;
    if (count < 2) return;
    pictures = frames.delays.map((_, i) => pictures[i] ?? h("img", { alt: "", draggable: false }));
    const strip = h(
      "div",
      { className: "strip" },
      ...pictures.map((picture, i) => {
        const frame = h("button", { className: "frame", title: t("Frame {number} of {count}", { number: i + 1, count }) }, picture, h("span", {}, String(i + 1)));
        frame.setAttribute("aria-selected", String(i === frames.current));
        frame.dataset.index = String(i);
        // Dragging a frame onto another moves it there.
        frame.addEventListener("pointerdown", (down) => {
          if (down.button !== 0) return;
          frame.setPointerCapture(down.pointerId);
          frame.addEventListener(
            "pointerup",
            (up) => {
              const over = document.elementFromPoint(up.clientX, up.clientY)?.closest<HTMLElement>(".frame");
              const to = Number(over?.dataset.index);
              if (over && to !== i) actions.move(i, to);
              else if (over) actions.go(i);
            },
            { once: true },
          );
        });
        return frame;
      }),
    );
    const ms = h("input", { type: "number", min: "10", value: String(frames.delays[frames.current]), title: t("How long this frame shows, in milliseconds") });
    ms.addEventListener("change", () => actions.delay(Math.round(Number(ms.value))));
    const onion = h("input", { type: "checkbox", checked: frames.onion });
    onion.addEventListener("change", () => actions.onion(onion.checked));
    const button = (text: string, title: string, click: () => void) => h("button", { textContent: text, title, onclick: click });
    const scrolled = root.querySelector(".strip")?.scrollLeft ?? 0;
    root.replaceChildren(
      h(
        "div",
        { className: "row" },
        button(frames.playing ? t("Stop") : t("Play"), t("Play the animation"), actions.play),
        button("+", t("New frame, copied from this one"), actions.add),
        button("−", t("Delete this frame"), actions.remove),
        ms,
        h("span", {}, "ms"),
        button(t("All frames"), t("Give every frame this time"), () => actions.delayAll(Math.round(Number(ms.value)))),
        h("label", {}, onion, t("Onion skin")),
      ),
      strip,
    );
    strip.scrollLeft = scrolled;
  }

  /** Redraws the small pictures, one at a time. */
  async function draw(picture: (index: number) => Promise<Uint8Array>) {
    for (const [i, image] of [...pictures].entries()) {
      const bytes = await picture(i);
      const old = image.src;
      image.src = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "image/png" }));
      if (old) URL.revokeObjectURL(old);
    }
  }

  return { show, draw };
}
