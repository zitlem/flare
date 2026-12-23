// The person's own swatches: a list of colors kept between runs.

export type Swatch = [number, number, number, number];

const MOST = 200;

export function tidySwatches(saved: unknown): Swatch[] {
  if (!Array.isArray(saved)) return [];
  const valid = (c: unknown): c is Swatch =>
    Array.isArray(c) && c.length === 4 && c.every((v) => Number.isInteger(v) && v >= 0 && v <= 255);
  return saved.filter(valid).slice(0, MOST);
}

const same = (a: Swatch, b: Swatch) => a.every((v, i) => v === b[i]);

/** The list with a color at its end, unless it is there already. */
export const added = (list: Swatch[], color: Swatch): Swatch[] =>
  list.some((c) => same(c, color)) ? list : [...list, color].slice(-MOST);

export const removed = (list: Swatch[], color: Swatch): Swatch[] => list.filter((c) => !same(c, color));
