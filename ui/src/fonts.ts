// Fetches system fonts from the native side when a drawing needs them.

import { invoke } from "@tauri-apps/api/core";
import type { Core } from "./core";

export const families: string[] = [];
const loading = new Map<string, Promise<void>>();

export async function listFonts() {
  families.push(...(await invoke<string[]>("font_families")));
}

/** What new text is written in: the Mac's usual font, or the nearest one installed. */
export const USUAL = "Helvetica Neue";
export const defaultFamily = (installed: string[]) =>
  [USUAL, "Arial", "Segoe UI", "Liberation Sans", "DejaVu Sans"].find((f) => installed.includes(f)) ??
  installed[0] ??
  USUAL;

/** Loads a family into the engine, and into the page for typing. Once only. */
export function loadFont(core: Core, family: string): Promise<void> {
  let done = loading.get(family);
  if (!done) {
    done = invoke<ArrayBuffer>("font_data", { family }).then(async (buffer) => {
      const view = new DataView(buffer);
      for (let at = 0; at + 4 <= buffer.byteLength; ) {
        const length = view.getUint32(at, true);
        await core.call("add_font", [new Uint8Array(buffer.slice(at + 4, at + 4 + length))]);
        at += 4 + length;
      }
    });
    loading.set(family, done);
  }
  return done;
}
