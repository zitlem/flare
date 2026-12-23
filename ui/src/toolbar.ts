// The tool buttons and their keys. Icons are simple drawings on a 20 by 20 grid.

import { t } from "./i18n.ts";
export const TOOLS: { id: string; name: string; keys: string[]; icon: string }[] = [
  { id: "select", name: t("Pointer"), keys: ["v", "0"], icon: "M5 2 L5 17 L9 13 L11.5 18 L14 17 L11.5 12 L17 12 Z" },
  { id: "points", name: t("Edit points"), keys: ["a", "1"], icon: "M6 3 L6 15 L9 12 L11 17 L13 16 L11 11 L15 11 Z M2 2 h3 v3 h-3 Z" },
  { id: "rect", name: t("Rectangle"), keys: ["r", "u"], icon: "M3 5 H17 V15 H3 Z" },
  { id: "ellipse", name: t("Ellipse"), keys: ["e"], icon: "M10 4 C18 4 18 16 10 16 C2 16 2 4 10 4 Z" },
  { id: "polygon", name: t("Polygon"), keys: ["q"], icon: "M10 2 L17 6 V14 L10 18 L3 14 V6 Z" },
  { id: "autoShape", name: t("Auto Shape"), keys: ["u"], icon: "M3 7 H11 V3 L17 10 L11 17 V13 H3 Z" },
  { id: "star", name: t("Star"), keys: ["s"], icon: "M10 2 L12 8 H18 L13 11.5 L15 18 L10 14 L5 18 L7 11.5 L2 8 H8 Z" },
  { id: "line", name: t("Line"), keys: ["n"], icon: "M3 17 L17 3" },
  { id: "pen", name: t("Pen"), keys: ["p"], icon: "M4 16 L6 9 L12 3 L17 8 L11 14 Z M4 16 L10 10" },
  { id: "pencil", name: t("Pencil"), keys: ["y"], icon: "M3 17 L4 13 L14 3 L17 6 L7 16 Z" },
  { id: "brush", name: t("Brush"), keys: ["b"], icon: "M17 3 L9 11 M9 11 C5 11 6 16 3 17 C8 19 11 16 9 11" },
  { id: "text", name: t("Text"), keys: ["t"], icon: "M4 4 H16 M10 4 V17 M7 17 H13" },
  { id: "gradient", name: t("Gradient"), keys: ["g"], icon: "M3 3 H17 V17 H3 Z M3 17 L17 3 M3 12 L12 3 M8 17 L17 8" },
  { id: "crop", name: t("Crop picture"), keys: ["c"], icon: "M5 2 V15 H18 M2 5 H15 V18" },
  { id: "knife", name: t("Knife"), keys: ["k"], icon: "M3 17 L12 8 M12 8 L17 3 C18 7 16 10 13 11 Z" },
  { id: "reshape", name: t("Reshape path"), keys: ["o"], icon: "M3 14 C7 14 7 5 10 5 C13 5 13 14 17 14 M10 2 V5 M8 3.5 L10 1.5 L12 3.5" },
  { id: "distort", name: t("Distort"), keys: ["'"], icon: "M5 4 L17 3 L14 17 L3 14 Z M3 3 h3 v3 h-3 Z" },
  { id: "paint", name: t("Paint on bitmap"), keys: ["j"], icon: "M12 3 L17 8 L9 16 H4 V11 Z M9 6 L14 11" },
  { id: "eraser", name: t("Eraser"), keys: ["d"], icon: "M3 13 L11 4 L17 10 L11 16 H6 Z M7 9 L13 14" },
  { id: "clone", name: t("Clone and heal (Option: pick source)"), keys: ["-"], icon: "M7 3 H13 L12 9 H16 V13 H4 V9 H8 Z M4 16 H16" },
  { id: "retouch", name: t("Dodge, burn, sharpen, blur"), keys: ["="], icon: "M10 3 C13 7 15 10 15 12.5 C15 19 5 19 5 12.5 C5 10 7 7 10 3 Z M10 9 V16" },
  { id: "bucket", name: t("Fill"), keys: ["f"], icon: "M4 9 L10 3 L16 9 L10 15 Z M17 12 C19 15 19 17 17 17 C15 17 15 15 17 12 Z" },
  { id: "marquee", name: t("Select pixels: rectangle"), keys: ["m"], icon: "M3 3 H6 M8 3 H12 M14 3 H17 V6 M17 8 V12 M17 14 V17 H14 M12 17 H8 M6 17 H3 V14 M3 12 V8 M3 6 V3" },
  { id: "ovalMarquee", name: t("Select pixels: oval"), keys: [], icon: "M10 3 C14 3 17 6 17 10 M17 10 C17 14 14 17 10 17 M10 17 C6 17 3 14 3 10 M3 10 C3 6 6 3 10 3" },
  { id: "polygonLasso", name: t("Select pixels: polygon lasso"), keys: [], icon: "M10 3 L17 8 L14 16 H5 L3 7 Z M6 16 L4 19" },
  { id: "lasso", name: t("Select pixels: lasso"), keys: ["l"], icon: "M10 3 C19 3 19 13 10 13 C1 13 1 3 10 3 Z M7 13 C5 15 8 17 5 18" },
  { id: "wand", name: t("Magic wand"), keys: ["w"], icon: "M3 17 L12 8 M14 3 V6 M14 10 V12 M10 8 H11 M17 8 H18 M11 5 L12 6 M16 10 L17 11 M17 5 L16 6" },
  { id: "slice", name: t("Export slice"), keys: ["x"], icon: "M2 6 H18 M2 14 H18 M6 2 V18 M14 2 V18" },
  { id: "eyedropper", name: t("Eyedropper (Option: stroke)"), keys: ["i"], icon: "M3 17 L4 13 L11 6 L14 9 L7 16 Z M11 4 L16 9 M13 6 C15 2 19 5 15 8" },
  { id: "hand", name: t("Hand"), keys: ["h"], icon: "M6 11 V5 M9 10 V3 M12 10 V4 M15 11 V6 M6 11 L4 9 C2 9 3 11 7 17 H13 C16 14 15 11 15 9" },
  { id: "zoom", name: t("Zoom (Option: out)"), keys: ["z"], icon: "M8.5 3 C16 3 16 14 8.5 14 C1 14 1 3 8.5 3 Z M12.5 12.5 L17 17" },
];

/** The tools as the toolbar shows them, grouped by the kind of work, as Fireworks does. */
export const GROUPS: [string, string[]][] = [
  [t("Select"), ["select", "points", "distort", "crop"]],
  [t("Bitmap"), ["marquee", "ovalMarquee", "lasso", "polygonLasso", "wand", "paint", "eraser", "clone", "retouch"]],
  [t("Vector"), ["line", "pen", "pencil", "brush", "rect", "ellipse", "polygon", "star", "autoShape", "text", "reshape", "knife"]],
  [t("Web"), ["slice"]],
  [t("Color"), ["eyedropper", "bucket", "gradient"]],
  [t("View"), ["hand", "zoom"]],
];

/** Tools the interface handles by itself. */
export const LOCAL = new Set(["eyedropper", "hand", "zoom"]);

const STORE = "flare.toolKeys";
const DEFAULTS = new Map(TOOLS.map((t) => [t.id, t.keys]));

/** Gives tools the keys a person chose; an empty value restores the usual ones. */
export function setKeys(chosen: Record<string, string>) {
  for (const tool of TOOLS) {
    const key = (chosen[tool.id] ?? "").trim().toLowerCase().slice(0, 1);
    tool.keys = key ? [key] : DEFAULTS.get(tool.id)!;
  }
  // A key given to one tool is taken from the others.
  for (const tool of TOOLS) {
    const taken = chosen[tool.id]?.trim().toLowerCase().slice(0, 1);
    if (!taken) continue;
    for (const other of TOOLS) if (other !== tool) other.keys = other.keys.filter((k) => k !== taken);
  }
  localStorage.setItem(STORE, JSON.stringify(chosen));
}

export function savedKeys(): Record<string, string> {
  try {
    return JSON.parse(localStorage.getItem(STORE) ?? "{}") as Record<string, string>;
  } catch {
    return {};
  }
}

export function toolbar(element: HTMLElement, choose: (id: string) => void) {
  const SVG = "http://www.w3.org/2000/svg";
  const make = (tool: (typeof TOOLS)[number]) => {
    const button = document.createElement("button");
    button.dataset.tool = tool.id;
    button.title = tool.keys.length ? `${tool.name} (${tool.keys[0].toUpperCase()})` : tool.name;
    button.onclick = () => choose(tool.id);
    const svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("viewBox", "0 0 20 20");
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", tool.icon);
    svg.append(path);
    button.append(svg);
    return button;
  };
  element.replaceChildren(
    ...GROUPS.flatMap(([name, ids]) => {
      const heading = document.createElement("div");
      heading.className = "group";
      heading.textContent = name;
      return [heading, ...ids.map((id) => make(TOOLS.find((tool) => tool.id === id)!))];
    }),
  );
}

export function showTool(element: HTMLElement, id: string) {
  for (const button of element.querySelectorAll<HTMLButtonElement>("button")) {
    button.setAttribute("aria-pressed", String(button.dataset.tool === id));
  }
}
