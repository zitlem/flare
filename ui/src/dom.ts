// Small helpers for building panels.

type Props = Record<string, unknown>;

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Props = {},
  ...children: (Node | string | null | undefined | false)[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined) continue;
    if (key in element) (element as unknown as Props)[key] = value;
    else element.setAttribute(key, String(value));
  }
  element.append(...(children.filter(Boolean) as (Node | string)[]));
  return element;
}

export const round = (v: number) => String(Math.round(v * 100) / 100);

/** A labelled number box that reports a value when it is committed. */
export function number(
  label: string,
  value: number,
  apply: (value: number) => void,
  extra: Props = {},
): HTMLLabelElement {
  const input = h("input", { type: "number", value: round(value), step: "any", ...extra });
  input.addEventListener("change", () => {
    const v = Number(input.value);
    if (input.value !== "" && Number.isFinite(v)) apply(v);
  });
  return h("label", { className: "field" }, h("span", {}, label), input);
}

export function check(label: string, value: boolean, apply: (value: boolean) => void): HTMLLabelElement {
  const input = h("input", { type: "checkbox", checked: value });
  input.addEventListener("change", () => apply(input.checked));
  return h("label", { className: "check" }, input, label);
}

export function button(label: string, title: string, click: () => void): HTMLButtonElement {
  return h("button", { textContent: label, title, onclick: click });
}

export function select(
  options: [string, string][],
  value: string,
  apply: (value: string) => void,
): HTMLSelectElement {
  const element = h("select", {}, ...options.map(([v, label]) => h("option", { value: v, textContent: label })));
  element.value = value;
  element.addEventListener("change", () => apply(element.value));
  return element;
}
