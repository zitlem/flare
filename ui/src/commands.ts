// The Commands window: write, save and run scripts.

import { t } from "./i18n.ts";
import { h, select } from "./dom";
import type { Job, Outcome } from "./script-worker";

const STORE = "flare.commands";
/** A script that runs longer than this is stopped. */
const LONGEST = 20_000;

export type Saved = Record<string, string>;

const EXAMPLE = `// flare.objects(), flare.selection, flare.select(id), flare.setFill("#ff0000"),
// flare.addRectangle(x, y, width, height), flare.move(dx, dy), flare.log(...)
for (const object of flare.objects()) {
  if (object.kind === "text") flare.log(object.text);
}
`;

export function savedCommands(): Saved {
  try {
    const saved = JSON.parse(localStorage.getItem(STORE) ?? "{}") as unknown;
    if (typeof saved !== "object" || saved === null) return {};
    return Object.fromEntries(Object.entries(saved).filter(([, v]) => typeof v === "string")) as Saved;
  } catch {
    return {};
  }
}

export const saveCommand = (name: string, source: string) =>
  localStorage.setItem(STORE, JSON.stringify({ ...savedCommands(), [name]: source }));

export function removeCommand(name: string) {
  const all = savedCommands();
  delete all[name];
  localStorage.setItem(STORE, JSON.stringify(all));
}

/** Runs a job in a worker of its own, which is thrown away afterwards. */
export function runJob(job: Job): Promise<Outcome> {
  const worker = new Worker(new URL("./script-worker.ts", import.meta.url), { type: "module" });
  return new Promise((resolve) => {
    const finish = (outcome: Outcome) => {
      clearTimeout(timer);
      worker.terminate();
      resolve(outcome);
    };
    const timer = setTimeout(() => finish({ report: "", failed: t("The script ran too long and was stopped.") }), LONGEST);
    worker.onmessage = (e: MessageEvent<Outcome>) => finish(e.data);
    worker.onerror = () => finish({ report: "", failed: t("The script could not be run; it may have used too much memory.") });
    worker.postMessage(job);
  });
}

/** `run` carries a script out on the front drawing and returns what to show. */
export function commandsPanel(run: (source: string) => Promise<string>, start: string = EXAMPLE) {
  document.getElementById("commands-panel")?.remove();
  const name = h("input", { type: "text", placeholder: t("Name"), value: "" });
  const source = h("textarea", { rows: 14, cols: 60, spellcheck: false, value: start });
  const output = h("pre", { className: "output" });
  const list = h("div", {});
  const fill = () => {
    const names = Object.keys(savedCommands()).sort();
    list.replaceChildren(
      select([["", t("Saved commands…")], ...names.map((n) => [n, n] as [string, string])], "", (chosen) => {
        if (!chosen) return;
        name.value = chosen;
        source.value = savedCommands()[chosen];
      }),
    );
  };
  fill();
  const button = (label: string, click: () => void, primary = false) =>
    h("button", { textContent: label, onclick: click, className: primary ? "primary" : "" });
  const box = h(
    "dialog",
    { id: "commands-panel", className: "floating wide" },
    h("h3", {}, t("Commands")),
    list,
    name,
    source,
    output,
    h(
      "div",
      { className: "row end" },
      button(t("Close"), () => box.remove()),
      button(t("Delete"), () => {
        removeCommand(name.value);
        fill();
      }),
      button(t("Save"), () => {
        if (!name.value.trim()) return void (output.textContent = t("Give it a name first."));
        saveCommand(name.value.trim(), source.value);
        fill();
      }),
      button(
        t("Run"),
        () => {
          output.textContent = t("Running…");
          void run(source.value).then((text) => (output.textContent = text));
        },
        true,
      ),
    ),
  );
  box.addEventListener("keydown", (e) => e.stopPropagation());
  document.body.append(box);
  box.show();
  source.focus();
}
