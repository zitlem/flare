// Which panels there are and the order they are in. No page is needed, so tests can run it.

import { t } from "./i18n.ts";
export const PANELS: [id: string, name: string][] = [
  ["pages", t("Pages")],
  ["properties", t("Properties")],
  ["layers-box", t("Layers")],
  ["library-box", t("Library")],
  ["history-box", t("History")],
];

/** Where a floating panel's top left is in the window. */
export type Place = { x: number; y: number };

export type Arrangement = {
  side: "left" | "right";
  width: number;
  order: string[];
  hidden: string[];
  floating: Record<string, Place>;
  /** The whole side bar floating over the canvas, and where; at the right edge if no place. */
  loose: boolean;
  at: Place | null;
  /** One panel at a time, chosen by tabs, instead of all of them one above the other. */
  tabs: boolean;
  tab: string;
  /** Headings of the sections that are closed up. */
  collapsed: string[];
};

/** Panels that can be tabs. The page list is small and stays above them. */
export const TABBED = ["properties", "layers-box", "library-box", "history-box"];

const place = (at: Partial<Place>): Place => ({ x: Math.max(0, Number(at.x) || 0), y: Math.max(0, Number(at.y) || 0) });

const [NARROW, WIDE] = [220, 560];

/** A usable arrangement from whatever was saved: every panel once, a sensible width. */
export function tidy(saved: Partial<Arrangement>): Arrangement {
  const known = PANELS.map(([id]) => id);
  const order = [...new Set((saved.order ?? []).filter((id) => known.includes(id)))];
  return {
    side: saved.side === "left" ? "left" : "right",
    width: Math.round(Math.min(WIDE, Math.max(NARROW, Number(saved.width) || 262))),
    order: [...order, ...known.filter((id) => !order.includes(id))],
    hidden: (saved.hidden ?? []).filter((id) => known.includes(id)),
    floating: Object.fromEntries(
      Object.entries(saved.floating ?? {})
        .filter(([id, at]) => known.includes(id) && at !== null && typeof at === "object")
        .map(([id, at]) => [id, place(at)]),
    ),
    loose: saved.loose === true,
    at: saved.at && typeof saved.at === "object" ? place(saved.at) : null,
    tabs: saved.tabs === true,
    tab: TABBED.includes(saved.tab ?? "") ? saved.tab! : TABBED[0],
    collapsed: Array.isArray(saved.collapsed) ? saved.collapsed.filter((name) => typeof name === "string") : [],
  };
}

/** Moves a panel to a position, counted from 0, shifting the others along. */
export function move(order: string[], id: string, to: number): string[] {
  const rest = order.filter((other) => other !== id);
  rest.splice(to, 0, id);
  return rest;
}
