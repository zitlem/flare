// Ready-made canvas sizes, and the ones used before.

import { t } from "./i18n.ts";
import type { Unit } from "./units";

export type Preset = { name: string; width: number; height: number; unit: Unit; ppi: number };

const screen = (name: string, width: number, height: number): Preset => ({ name, width, height, unit: "px", ppi: 96 });
const paper = (name: string, width: number, height: number, unit: Unit): Preset => ({ name, width, height, unit, ppi: 300 });

export const PRESETS: Preset[] = [
  screen(t("Full HD"), 1920, 1080),
  screen(t("HD"), 1280, 720),
  screen(t("4K"), 3840, 2160),
  screen(t("Square post"), 1080, 1080),
  screen(t("Story"), 1080, 1920),
  screen(t("Link preview"), 1200, 630),
  paper(t("Letter"), 8.5, 11, "in"),
  paper(t("A4"), 210, 297, "mm"),
  paper(t("A5"), 148, 210, "mm"),
  paper(t("Photo 4 × 6"), 4, 6, "in"),
  paper(t("Business card"), 3.5, 2, "in"),
];

/** A size in pixels, with what it was typed in. */
export type Recent = { width: number; height: number; unit: Unit; ppi: number };

const KEY = "flare.recentSizes";
const MOST = 8;

export function recentSizes(): Recent[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]") as Recent[];
    return list.filter((s) => s.width > 0 && s.height > 0 && s.ppi > 0).slice(0, MOST);
  } catch {
    return [];
  }
}

/** Puts a size at the front of the recent ones. */
export function rememberSize({ width, height, unit, ppi }: Recent) {
  const others = recentSizes().filter((s) => s.width !== width || s.height !== height || s.ppi !== ppi);
  localStorage.setItem(KEY, JSON.stringify([{ width, height, unit, ppi }, ...others].slice(0, MOST)));
}
