// Typing into a text object: a box laid over it in the same font, size and place.

import { css } from "./color";
import { h } from "./dom";
import type { EditText } from "./types";
import type { View } from "./view";

/** Characters picked out while typing, counted as characters rather than UTF-16 units. */
export type TextRange = { text: string; start: number; end: number };

export type Editor = { id: number; place: (view: View) => void; finish: () => void };

export function editText(
  stage: HTMLElement,
  edit: EditText,
  view: View,
  done: (text: string, picked: TextRange) => void,
): Editor {
  const s = edit.spec;
  const box = h("textarea", { id: "text-input", value: s.text, spellcheck: false, wrap: s.width ? "soft" : "off" });
  Object.assign(box.style, {
    font: `${s.italic ? "italic " : ""}${s.weight} ${s.size}px/${s.line_height} "${s.font}"`,
    letterSpacing: `${s.spacing}px`,
    textAlign: s.align,
    textDecoration: s.underline ? "underline" : "none",
    color: css(edit.color),
    whiteSpace: s.width ? "pre-wrap" : "pre",
    fontKerning: s.options.noKerning ? "none" : "normal",
  });
  if (s.options.leading) box.style.lineHeight = `${s.options.leading}px`;
  if (s.options.vertical !== "off") {
    box.style.writingMode = s.options.vertical === "rightToLeft" ? "vertical-rl" : "vertical-lr";
    box.style.textOrientation = "upright";
  }
  const fit = () => {
    if (s.options.vertical !== "off") {
      box.style.width = box.style.height = "0px";
      box.style.width = `${box.scrollWidth + s.size}px`;
      box.style.height = `${s.width ?? box.scrollHeight + s.size}px`;
      return;
    }
    box.style.width = `${s.width ?? 20}px`;
    box.style.height = "0px";
    if (!s.width) box.style.width = `${box.scrollWidth + s.size}px`;
    box.style.height = `${Math.max(box.scrollHeight, s.size * s.line_height)}px`;
  };
  const place = (v: View) => {
    const [a, b, c, d, e, f] = edit.transform;
    const k = v.zoom;
    box.style.transform = `matrix(${a * k}, ${b * k}, ${c * k}, ${d * k}, ${e * k + v.x}, ${f * k + v.y})`;
    box.style.left = box.style.top = "0";
  };
  let finished = false;
  const finish = () => {
    if (finished) return;
    finished = true;
    const text = box.value;
    const count = (units: number) => [...text.slice(0, units)].length;
    const picked = { text, start: count(box.selectionStart), end: count(box.selectionEnd) };
    box.remove();
    done(text, picked);
  };
  box.addEventListener("input", fit);
  box.addEventListener("blur", finish);
  box.addEventListener("keydown", (event) => {
    event.stopPropagation();
    if (event.key === "Escape" || (event.key === "Enter" && (event.metaKey || event.ctrlKey))) box.blur();
  });
  stage.append(box);
  place(view);
  fit();
  // The pointer that asked for the box is still down and would take the keyboard back.
  setTimeout(() => {
    box.focus();
    box.select();
  });
  return { id: edit.id, place, finish };
}
