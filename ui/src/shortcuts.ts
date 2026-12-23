// The menu shortcuts a person has changed, and the dialog that changes them.

import { DICTIONARIES, language, t } from "./i18n.ts";
import { invoke } from "@tauri-apps/api/core";
import { ask, choose, type Field } from "./dialogs";

type Shortcut = { menu: string; id: string; text: string; usual: string };

const STORE = "flare.menuKeys";

function saved(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(STORE) ?? "{}") as Record<string, string>;
  } catch {
    return {};
  }
}

/** The same keys written in another order or with another name for a modifier. */
export function normal(keys: string): string {
  return keys
    .toLowerCase()
    .split("+")
    .map((k) => k.trim())
    .map((k) => (k === "cmdorctrl" || k === "command" ? "cmd" : k === "option" ? "alt" : k))
    .sort()
    .join("+");
}

/** Two items given the same keys, as their names. */
export function clash(items: { text: string; keys: string }[]): [string, string] | null {
  const seen = new Map<string, string>();
  for (const { text, keys } of items) {
    if (!keys.trim()) continue;
    const other = seen.get(normal(keys));
    if (other) return [other, text];
    seen.set(normal(keys), text);
  }
  return null;
}

/** The menu's words in the chosen language. */
const menuWords = () => (language() === "en" ? {} : DICTIONARIES[language()]);

export async function applyShortcuts() {
  const chosen = saved();
  if (Object.keys(chosen).length || language() !== "en") await invoke("set_shortcuts", { chosen, words: menuWords() });
}

export async function editShortcuts() {
  const all = await invoke<Shortcut[]>("menu_shortcuts");
  let current = saved();
  for (;;) {
    const fields: Field[] = all.map((s) => ({
      key: s.id,
      label: `${t(s.menu)} › ${t(s.text)}`,
      value: current[s.id] ?? s.usual,
      type: "text",
    }));
    const answer = await ask(t("Menu shortcuts (for example Cmd+Shift+K; empty for none)"), fields, t("Save"));
    if (!answer) return;
    // Only what differs from the usual is kept, so later defaults still apply.
    current = Object.fromEntries(
      all.filter((s) => normal(answer[s.id]) !== normal(s.usual)).map((s) => [s.id, answer[s.id].trim()]),
    );
    const twice = clash(all.map((s) => ({ text: `${t(s.menu)} › ${t(s.text)}`, keys: answer[s.id] })));
    if (twice) {
      await choose(t("Same keys twice"), t("{first} and {second} have the same shortcut.", { first: twice[0], second: twice[1] }), [t("Change")]);
      continue;
    }
    const refused = await invoke<string[]>("set_shortcuts", { chosen: current, words: menuWords() });
    if (refused.length) {
      const names = all.filter((s) => refused.includes(s.id)).map((s) => s.text);
      await choose(t("Keys not understood"), t("These kept their usual shortcut: {names}.", { names: names.map((n) => t(n)).join(", ") }), [t("Change")]);
      continue;
    }
    localStorage.setItem(STORE, JSON.stringify(current));
    return;
  }
}
