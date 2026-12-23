import { t } from "./i18n.ts";
import { h, select } from "./dom";

export type Field = { key: string; label: string; value: string; type?: string; options?: [string, string][] };

/** Asks for a few values. Resolves to null when cancelled. */
export function ask(title: string, fields: Field[], confirm = t("OK")): Promise<Record<string, string> | null> {
  const inputs = fields.map((f) => {
    const input = f.options
      ? select(f.options, f.value, () => {})
      : h("input", { type: f.type ?? "number", value: f.value });
    return [f, input] as const;
  });
  const dialog = h(
    "dialog",
    {},
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, title),
      ...inputs.map(([f, input]) => h("label", { className: "field" }, h("span", {}, f.label), input)),
      h(
        "div",
        { className: "row end" },
        h("button", { value: "cancel", formNoValidate: true }, t("Cancel")),
        h("button", { value: "ok", className: "primary" }, confirm),
      ),
    ),
  );
  // Return should confirm, not press the first button.
  dialog.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      dialog.close("ok");
    }
  });
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      const values = Object.fromEntries(inputs.map(([f, input]) => [f.key, input.value]));
      dialog.remove();
      resolve(dialog.returnValue === "ok" ? values : null);
    });
  });
}

/** A menu at the pointer. */
export function popup(x: number, y: number, items: ([string, () => void] | null)[]) {
  document.querySelector(".popup")?.remove();
  const menu = h(
    "div",
    { className: "popup" },
    ...items.map((item) =>
      item
        ? h("button", {
            textContent: item[0],
            onclick: () => {
              menu.remove();
              item[1]();
            },
          })
        : h("hr"),
    ),
  );
  document.body.append(menu);
  menu.style.left = `${Math.min(x, innerWidth - menu.offsetWidth - 4)}px`;
  menu.style.top = `${Math.min(y, innerHeight - menu.offsetHeight - 4)}px`;
  const close = (e: Event) => {
    if (e.target instanceof Node && menu.contains(e.target)) return;
    menu.remove();
    removeEventListener("pointerdown", close, true);
  };
  addEventListener("pointerdown", close, true);
}

/** A question with a few answers. Resolves to the chosen one; Escape gives the last. */
export function choose(title: string, message: string, answers: string[]): Promise<string> {
  const dialog = h(
    "dialog",
    {},
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, title),
      h("p", { className: "message" }, message),
      h(
        "div",
        { className: "row end" },
        ...[...answers].reverse().map((a) => h("button", { value: a, className: a === answers[0] ? "primary" : "" }, a)),
      ),
    ),
  );
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(dialog.returnValue || answers[answers.length - 1]);
    });
  });
}
