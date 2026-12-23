// The Find and Replace and Check Spelling windows. They leave the drawing visible and usable.

import { t } from "./i18n.ts";
import { h, select } from "./dom.ts";
import type { Command } from "./types";

export type Mistake = { start: number; length: number; word: string; guesses: string[] };

/** The text with one mistake put right. Places are in UTF-16 units, as JavaScript counts. */
export const corrected = (text: string, mistake: { start: number; length: number }, word: string) =>
  text.slice(0, mistake.start) + word + text.slice(mistake.start + mistake.length);

function panel(id: string, ...children: Node[]): HTMLDialogElement {
  document.getElementById(id)?.remove();
  const box = h("dialog", { id, className: "floating" }, ...children);
  box.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Escape") box.remove();
  });
  document.body.append(box);
  box.show();
  return box;
}

const field = (label: string, input: Node) => h("label", { className: "field" }, h("span", {}, label), input);

export function findPanel(run: (command: Command) => Promise<unknown>, report: (message: string) => void) {
  const kind = select(
    [["text", t("Text")], ["font", t("Font")], ["color", t("Color (#rrggbb)")], ["link", t("Link")]],
    "text",
    () => {},
  );
  const find = h("input", { type: "text" });
  const replace = h("input", { type: "text" });
  const matchCase = h("input", { type: "checkbox" });
  const wholeWord = h("input", { type: "checkbox" });
  const selectionOnly = h("input", { type: "checkbox" });
  const search = () => ({
    kind: kind.value,
    find: find.value,
    replace: replace.value,
    matchCase: matchCase.checked,
    wholeWord: wholeWord.checked,
  });
  const next = async () => {
    if (find.value) await run({ cmd: "findNext", search: search() });
  };
  const all = async () => {
    if (!find.value) return;
    await run({ cmd: "replaceAll", search: search(), selectionOnly: selectionOnly.checked });
    report(t("Replaced. Undo takes it back."));
  };
  find.addEventListener("keydown", (e) => e.key === "Enter" && void next());
  const check = (input: HTMLInputElement, label: string) => h("label", { className: "check" }, input, label);
  const box: HTMLDialogElement = panel(
    "find-panel",
    h("h3", {}, t("Find and Replace")),
    field(t("Look for"), kind),
    field(t("Find"), find),
    field(t("Replace"), replace),
    check(matchCase, t("Match case")),
    check(wholeWord, t("Whole word")),
    check(selectionOnly, t("Replace in selection only")),
    h(
      "div",
      { className: "row end" },
      h("button", { textContent: t("Close"), onclick: () => box.remove() }),
      h("button", { textContent: t("Find next"), onclick: () => void next() }),
      h("button", { textContent: t("Replace all"), className: "primary", onclick: () => void all() }),
    ),
  );
  find.focus();
}

export type Spelling = {
  /** The page's texts. */
  texts: () => Promise<[number, string][]>;
  check: (text: string) => Promise<Mistake[]>;
  /** Selects a text so that it can be seen. */
  show: (id: number) => Promise<unknown>;
  change: (id: number, text: string) => Promise<unknown>;
};

/** Goes through the page's words one mistake at a time. */
export async function spellingPanel(calls: Spelling) {
  const ignored = new Set<string>();
  const body = h("div", {});
  const box: HTMLDialogElement = panel(
    "spelling-panel",
    h("h3", {}, t("Check Spelling")),
    body,
    h("div", { className: "row end" }, h("button", { textContent: t("Close"), onclick: () => box.remove() })),
  );
  async function step() {
    for (const [id, text] of await calls.texts()) {
      const mistake = (await calls.check(text)).find((m) => !ignored.has(m.word));
      if (!mistake) continue;
      await calls.show(id);
      const word = h("input", { type: "text", value: mistake.guesses[0] ?? mistake.word });
      const change = async (to: string) => {
        await calls.change(id, corrected(text, mistake, to));
        // Kept as it is, it would be found again.
        if (to === mistake.word) ignored.add(mistake.word);
        await step();
      };
      body.replaceChildren(
        h("p", {}, t("Not in the dictionary: "), h("strong", {}, mistake.word)),
        h(
          "div",
          { className: "row" },
          ...mistake.guesses.map((g) => h("button", { textContent: g, onclick: () => (word.value = g) })),
        ),
        field(t("Change to"), word),
        h(
          "div",
          { className: "row" },
          h("button", {
            textContent: t("Ignore"),
            onclick: () => {
              ignored.add(mistake.word);
              void step();
            },
          }),
          h("button", { textContent: t("Change"), className: "primary", onclick: () => void change(word.value) }),
        ),
      );
      return;
    }
    body.replaceChildren(h("p", {}, t("No more mistakes on this page.")));
  }
  await step().catch((error) => body.replaceChildren(h("p", { className: "warning" }, String(error))));
}
