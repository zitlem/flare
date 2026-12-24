// Drawings closed without saving: kept for a while, and the window that brings them back.

import { invoke } from "@tauri-apps/api/core";
import { t } from "./i18n.ts";
import { h, select } from "./dom";

export type Kept = { key: string; name: string; days_ago: number };

const STORE = "flare.keepDiscarded";

/** How many days they are kept; 0 keeps none. */
export const keepDays = () => Number(localStorage.getItem(STORE) ?? "30");

/** Puts the recovery copy just written aside instead of deleting it. */
export async function keepDiscarded(key: string) {
  if (keepDays() > 0) await invoke("discarded_keep", { key });
}

const list = () => invoke<Kept[]>("discarded_list", { days: keepDays() });

/** Drops what has had its time, without showing anything. */
export const tidy = () => list().then(() => undefined);

export const read = async (key: string) => new Uint8Array(await invoke<ArrayBuffer>("discarded_read", { key }));
export const forget = (key: string) => invoke("discarded_remove", { key });

/** Shows what is kept. Resolves to the one to bring back, or null. */
export async function pickDiscarded(): Promise<Kept | null> {
  let chosen: Kept | null = null;
  const rows = h("div", { className: "kept" });
  const show = async () => {
    const found = await list();
    rows.replaceChildren(
      ...found.map((kept) =>
        h(
          "div",
          { className: "row" },
          h("span", { className: "name" }, kept.name),
          h("small", {}, kept.days_ago ? t("{count} days ago", { count: kept.days_ago }) : t("Today")),
          h("button", { type: "button", onclick: () => ((chosen = kept), dialog.close()) }, t("Open")),
          h("button", { type: "button", onclick: () => void forget(kept.key).then(show) }, t("Delete")),
        ),
      ),
    );
    if (!found.length) rows.replaceChildren(h("p", { className: "message" }, t("Nothing is being kept.")));
  };
  const days = select(
    [["0", t("Do not keep")], ["1", t("1 day")], ["7", t("7 days")], ["30", t("30 days")], ["90", t("90 days")], ["36500", t("Until I delete them")]],
    String(keepDays()),
    (value) => {
      localStorage.setItem(STORE, value);
      void show();
    },
  );
  const dialog = h(
    "dialog",
    { className: "discarded" },
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, t("Closed without saving")),
      rows,
      h("label", { className: "field" }, h("span", {}, t("Keep them for")), days),
      h("div", { className: "row end" }, h("button", { className: "primary" }, t("Close"))),
    ),
  );
  await show();
  document.body.append(dialog);
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(chosen);
    });
  });
}
