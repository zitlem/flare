// Settings are kept in Flare/settings.json in the home folder. The app puts them into local
// storage before the page runs; every change is written back from here.

import { invoke } from "@tauri-apps/api/core";

const ours = (key: string) => key === "unit" || (key.startsWith("flare.") && key !== "flare.clipart");

let waiting: ReturnType<typeof setTimeout> | undefined;

function write() {
  clearTimeout(waiting);
  waiting = setTimeout(() => {
    const keys = Object.keys(localStorage).filter(ours).sort();
    const all = Object.fromEntries(keys.map((key) => [key, localStorage.getItem(key)]));
    const bytes = new TextEncoder().encode(JSON.stringify(all, null, 1));
    void invoke("data_write", bytes, { headers: { path: "settings.json" } });
  }, 300);
}

export function keepSettings() {
  for (const method of ["setItem", "removeItem"] as const) {
    const real = Storage.prototype[method] as (...args: string[]) => void;
    Storage.prototype[method] = function (this: Storage, ...args: string[]) {
      real.apply(this, args);
      if (this === localStorage && ours(args[0])) write();
    };
  }
  // The first time, this writes what was set before there was a file.
  write();
}
