// The interface's words. The English text is the key; the language files under lang/ say what
// to show for it. A word without a translation shows in English.

import en from "./lang/en.json" with { type: "json" };
import es from "./lang/es.json" with { type: "json" };
import ru from "./lang/ru.json" with { type: "json" };

export const LANGUAGES: [string, string][] = [["en", "English"], ["ru", "Русский"], ["es", "Español"]];

export const DICTIONARIES: Record<string, Record<string, string>> = { en, ru, es };

const STORE = "flare.language";

/** The chosen language, or the system's if Flare has it. */
export function language(): string {
  const chosen = typeof localStorage === "undefined" ? null : localStorage.getItem(STORE);
  const system = typeof navigator === "undefined" ? "en" : navigator.language.slice(0, 2);
  const wanted = chosen ?? system;
  return wanted in DICTIONARIES ? wanted : "en";
}

export const chooseLanguage = (code: string) => localStorage.setItem(STORE, code);

const words = DICTIONARIES[language()];

const PC = typeof navigator !== "undefined" && /Windows|Linux/.test(navigator.userAgent);

/** The Mac's key names, written as they are on a PC. */
export const pcKeys = (text: string) =>
  text.replace(/⇧⌘/g, "Ctrl+Shift+").replace(/⌘|Cmd\+/g, "Ctrl+").replace(/Option/g, "Alt");

/** `text` in the chosen language, with each `{name}` replaced by that value. */
export function t(text: string, values?: Record<string, string | number>): string {
  const word = words[text] || text;
  const found = PC ? pcKeys(word) : word;
  return values ? found.replace(/\{(\w+)\}/g, (whole, name: string) => String(values[name] ?? whole)) : found;
}

/**
 * A message from the engine, which puts whole phrases together: each phrase that the language
 * files know is replaced, the longest first.
 */
export function translateMessage(message: string, dictionary: Record<string, string> = words): string {
  if (dictionary[message]) return dictionary[message];
  return Object.keys(dictionary)
    .filter((key) => key.length > 8 && dictionary[key] && dictionary[key] !== key && message.includes(key))
    .sort((a, b) => b.length - a.length)
    .reduce((out, key) => out.replaceAll(key, dictionary[key]), message);
}

/** Translates the fixed words of the page itself, once. */
export function translatePage(root: ParentNode) {
  for (const element of root.querySelectorAll<HTMLElement>("[title]")) element.title = t(element.title);
  for (const element of root.querySelectorAll<HTMLElement>("button, summary, p")) {
    if (element.childElementCount === 0 && element.textContent) element.textContent = t(element.textContent.trim());
  }
}
