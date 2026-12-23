// Showing and typing sizes in other units. The engine always works in pixels.

import { t } from "./i18n.ts";
export const UNITS = ["px", "in", "cm", "mm", "pt", "pc"] as const;
export type Unit = (typeof UNITS)[number];

export const NAMES: [Unit, string][] = [
  ["px", t("Pixels")], ["in", t("Inches")], ["cm", t("Centimeters")],
  ["mm", t("Millimeters")], ["pt", t("Points")], ["pc", t("Picas")],
];

const PER_INCH = { in: 1, cm: 2.54, mm: 25.4, pt: 72, pc: 6 };

/** Pixels in one unit at `ppi` pixels to an inch. */
export function pixelsPer(unit: Unit, ppi: number): number {
  return unit === "px" ? 1 : ppi / PER_INCH[unit];
}

/** A length in pixels, written in a unit with as many decimals as it needs. */
export function inUnit(pixels: number, unit: Unit, ppi: number): number {
  const scale = unit === "px" || unit === "mm" || unit === "pt" ? 100 : 1000;
  return Math.round((pixels / pixelsPer(unit, ppi)) * scale) / scale;
}

export function asUnit(value: unknown): Unit {
  return UNITS.find((u) => u === value) ?? "px";
}
