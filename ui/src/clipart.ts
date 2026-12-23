// Clipart as SVG, and the pieces a person has saved. No page is needed, so tests can run it.

import { ART, type Art } from "./clipart-art.ts";

export { ART, type Art };

export const svgOf = (art: Art) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${art.width}" height="${art.height}" viewBox="${art.x} ${art.y} ${art.width} ${art.height}">${art.body}</svg>`;

/** A piece drawn into a box, centred, keeping its shape. */
export function fitted(id: string, x: number, y: number, width: number, height: number): string {
  const art = ART.find((a) => a.id === id)!;
  const scale = Math.min(width / art.width, height / art.height);
  const left = x + (width - art.width * scale) / 2 - art.x * scale;
  const top = y + (height - art.height * scale) / 2 - art.y * scale;
  const n = (value: number) => Math.round(value * 1000) / 1000;
  return `<g transform="translate(${n(left)} ${n(top)}) scale(${n(scale)})">${art.body}</g>`;
}

export type Saved = { name: string; svg: string };

const STORE = "flare.clipart";

export function savedArt(): Saved[] {
  try {
    const list = JSON.parse(localStorage.getItem(STORE) ?? "[]") as Saved[];
    return list.filter((s) => typeof s?.name === "string" && typeof s.svg === "string");
  } catch {
    return [];
  }
}

/** Throws when there is no more room. */
export const keepArt = (list: Saved[]) => localStorage.setItem(STORE, JSON.stringify(list));
