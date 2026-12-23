// Keys as they are written for menu shortcuts.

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

export type Press = { code: string; key: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean };

const CODES: Record<string, string> = {
  Equal: "=", Minus: "-", Quote: "'", Semicolon: ";", BracketLeft: "[", BracketRight: "]",
  Comma: ",", Period: ".", Slash: "/", Backslash: "\\", Backquote: "`",
  ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
};

/** The Ctrl shortcut a key press makes, in the form `normal` gives, or null. */
export function pressed(event: Press): string | null {
  if (!event.ctrlKey || event.metaKey) return null;
  // The letter typed, so other Latin layouts work; else the key's place, for Cyrillic and others.
  const key = /^[a-z]$/i.test(event.key)
    ? event.key
    : (CODES[event.code] ?? /^(?:Key|Digit|Numpad)(\w)$/.exec(event.code)?.[1] ?? /^F\d+$/.exec(event.code)?.[0]);
  if (!key) return null;
  return normal(["ctrl", event.altKey && "alt", event.shiftKey && "shift", key].filter(Boolean).join("+"));
}

export const onPc = (keys: string) => normal(keys.replace(/cmdorctrl|command|control|cmd/gi, "ctrl"));
