// The menu shortcuts a person has changed, and the dialog that changes them.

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

export async function applyShortcuts() {
  const chosen = saved();
  if (Object.keys(chosen).length) await invoke("set_shortcuts", { chosen });
}

export async function editShortcuts() {
  const all = await invoke<Shortcut[]>("menu_shortcuts");
  let current = saved();
  for (;;) {
    const fields: Field[] = all.map((s) => ({
      key: s.id,
      label: `${s.menu} › ${s.text}`,
      value: current[s.id] ?? s.usual,
      type: "text",
    }));
    const answer = await ask("Menu shortcuts (for example Cmd+Shift+K; empty for none)", fields, "Save");
    if (!answer) return;
    // Only what differs from the usual is kept, so later defaults still apply.
    current = Object.fromEntries(
      all.filter((s) => normal(answer[s.id]) !== normal(s.usual)).map((s) => [s.id, answer[s.id].trim()]),
    );
    const twice = clash(all.map((s) => ({ text: `${s.menu} › ${s.text}`, keys: answer[s.id] })));
    if (twice) {
      await choose("Same keys twice", `${twice[0]} and ${twice[1]} have the same shortcut.`, ["Change"]);
      continue;
    }
    const refused = await invoke<string[]>("set_shortcuts", { chosen: current });
    if (refused.length) {
      const names = all.filter((s) => refused.includes(s.id)).map((s) => s.text);
      await choose("Keys not understood", `These kept their usual shortcut: ${names.join(", ")}.`, ["Change"]);
      continue;
    }
    localStorage.setItem(STORE, JSON.stringify(current));
    return;
  }
}
