// Changing the points of a curve. Both numbers of a point run from 0 to 255.

export type Points = [number, number][];

const clamp = (v: number) => Math.round(Math.min(255, Math.max(0, v)));

/** The points with one moved; it cannot pass its neighbours. */
export function move(points: Points, index: number, x: number, y: number): Points {
  const low = index > 0 ? points[index - 1][0] + 1 : 0;
  const high = index < points.length - 1 ? points[index + 1][0] - 1 : 255;
  return points.map((p, i) => (i === index ? [clamp(Math.min(high, Math.max(low, x))), clamp(y)] : p));
}

/** The points with one more, and its place among them. */
export function add(points: Points, x: number, y: number): [Points, number] {
  const at = points.findIndex((p) => p[0] >= x);
  const index = at < 0 ? points.length : at;
  if (points[index]?.[0] === clamp(x)) return [points, index];
  const next: Points = [...points.slice(0, index), [clamp(x), clamp(y)], ...points.slice(index)];
  return [next, index];
}
