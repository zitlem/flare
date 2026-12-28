// Clipart names and views, and the pieces a person has saved. No page is needed, so tests
// can run it.

/** What the repository says about a category. */
export type Category = {
  category: string;
  name: Record<string, string>;
  kind?: string;
  /** Its pieces fill the canvas and go behind. */
  scene?: boolean;
  /** Its pieces are offered turned a little first. */
  turned?: boolean;
  /** Its pieces are line art to colour in, listed apart from the painted ones. */
  coloring?: boolean;
};

/** The kinds of content this Flare can use. Others are left alone. */
export const KINDS = ["clipart", "texture"];

/** The category's name in `language`, or the nearest thing to one. */
export const categoryName = (c: Category, language: string) =>
  c.name?.[language] ?? c.name?.en ?? c.category[0].toUpperCase() + c.category.slice(1);

/** Whether a folder's pieces are for colouring in. A folder the repository does not list is not. */
export const isColoring = (categories: Category[], category: string) =>
  categories.some((c) => c.category === category && c.coloring);

/** A colouring category's name without the "Colouring:" that older versions need to tell it apart. */
export const shortName = (c: Category, language: string) => {
  const name = categoryName(c, language);
  if (!c.coloring) return name;
  const short = name.slice(name.indexOf(":") + 1).trim();
  return short ? short[0].toUpperCase() + short.slice(1) : name;
};

/** A scene cut to the shape of a canvas and sized to cover it. */
export function covering(svg: string, width: number, height: number): string {
  const [, x, y, w, h] = (/viewBox="([-\d.]+) ([-\d.]+) ([\d.]+) ([\d.]+)"/.exec(svg) ?? []).map(Number);
  if (!w || !h || !width || !height) return svg;
  const scale = Math.max(width / w, height / h);
  const [cw, ch] = [width / scale, height / scale];
  return svg
    .replace(/<svg[^>]*>/, (tag) =>
      tag
        .replace(/ width="[^"]*"/, ` width="${width}"`)
        .replace(/ height="[^"]*"/, ` height="${height}"`)
        .replace(/ viewBox="[^"]*"/, ` viewBox="${x + (w - cw) / 2} ${y + (h - ch) / 2} ${cw} ${ch}"`),
    );
}

/** The order views are offered in. A piece's own file is the front. */
export const VIEWS = ["front", "threequarter", "side", "back"];

export type Piece = { id: string; category: string; name: string; views: [view: string, url: string][] };

// File names of the Russian letters, in the alphabet's order.
const RUSSIAN = "a be ve ge de ye yo zhe ze i short_i ka el em en o pe er es te u ef kha tse che sha shcha hard_sign yery soft_sign e yu ya".split(" ");

/** A letter or digit is called by itself, and keeps its place in the alphabet. */
export function lettering(id: string): { name: string; place: string } | null {
  const [, kind, which] = /^(english|russian|number)_(\w+)$/.exec(id) ?? [];
  if (kind === "english") return { name: which.toUpperCase(), place: `1${which}` };
  if (kind === "number") return { name: which, place: `3${which}` };
  const at = RUSSIAN.indexOf(which);
  if (kind !== "russian" || at < 0) return null;
  // Ё sits outside the others in Unicode, between Е and Ж here.
  const name = at === 6 ? "Ё" : String.fromCharCode(0x410 + (at > 6 ? at - 1 : at));
  return { name, place: `2${String(at).padStart(2, "0")}` };
}

/** "art/people/princess--side.svg" is the side view of the princess, one of the people. */
export function pieces(files: Record<string, string>, turned: string[] = []): Piece[] {
  const found = new Map<string, Piece>();
  for (const [path, url] of Object.entries(files)) {
    const [, category, file] = /([^/]+)\/([^/]+)\.svg$/.exec(path) ?? [];
    if (!file) continue;
    const [id, view = "front"] = file.split("--");
    const words = id.replace(/[-_]/g, " ");
    // Two categories may use the same file name.
    const key = `${category}/${id}`;
    const piece = found.get(key) ?? { id, category, name: lettering(id)?.name ?? words[0].toUpperCase() + words.slice(1), views: [] };
    piece.views.push([view, url]);
    found.set(key, piece);
  }
  for (const piece of found.values()) {
    // A machine seen head-on is hard to make out, so it is offered turned a little first.
    const order = turned.includes(piece.category) || /saurus|ceratops|^sled$/.test(piece.id)
      ? ["threequarter", "side", "front", "back"]
      : VIEWS;
    piece.views.sort((a, b) => order.indexOf(a[0]) - order.indexOf(b[0]));
  }
  const place = (p: Piece) => lettering(p.id)?.place ?? p.name;
  return [...found.values()].sort((a, b) => place(a).localeCompare(place(b)));
}

/** A piece drawn into a box, centred, keeping its shape. */
export function fitted(svg: string, x: number, y: number, width: number, height: number): string {
  const [, vx, vy, vw, vh] = (/viewBox="([-\d.]+) ([-\d.]+) ([\d.]+) ([\d.]+)"/.exec(svg) ?? []).map(Number);
  const body = svg.slice(svg.indexOf(">", svg.indexOf("<svg")) + 1, svg.lastIndexOf("</svg>"));
  if (!vw || !vh) return "";
  const scale = Math.min(width / vw, height / vh);
  const left = x + (width - vw * scale) / 2 - vx * scale;
  const top = y + (height - vh * scale) / 2 - vy * scale;
  const n = (value: number) => Math.round(value * 1000) / 1000;
  return `<g transform="translate(${n(left)} ${n(top)}) scale(${n(scale)})">${body}</g>`;
}

export type Saved = { name: string; svg: string };

/** Pieces an earlier version kept inside the app, to be moved into files. */
export function earlierPieces(): Saved[] {
  try {
    const list = JSON.parse(localStorage.getItem("flare.clipart") ?? "[]") as Saved[];
    return list.filter((p) => typeof p?.name === "string" && typeof p.svg === "string");
  } catch {
    return [];
  }
}
