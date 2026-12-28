// The Library panel: clipart to tap or drag onto the drawing. Holding a piece that has
// several views offers them.

import { type Category, covering, earlierPieces, isColoring, type Piece, pieces, shortName } from "./clipart.ts";
import { popup } from "./dialogs";
import { catalog, download, drawing, files, keepPiece, MINE, removePiece } from "./store";
import { h } from "./dom";
import { language, t } from "./i18n.ts";

/** `at` is where it was dropped in the window; without it, the middle of the view. */
type Place = (svg: string, name: string, at?: { x: number; y: number }, scene?: boolean) => void;

let PIECES: Piece[] = [];
/** The categories as the repository lists them; empty until something is downloaded. */
let CATALOG: Category[] = [];
/** The files of the person's own pieces. */
let OWN: string[] = [];

/** Takes in what has been downloaded. A source is a file's address or a stored key. */
async function refresh() {
  const found = await files();
  const art: Record<string, string> = {};
  for (const path of found) {
    if (path.startsWith(`${MINE}/`)) continue;
    art[`./art/${path.replace(/\.\w+$/, "")}.svg`] = `store:${path}`;
  }
  OWN = found.filter((path) => path.startsWith(`${MINE}/`));
  CATALOG = await catalog();
  PIECES = pieces(art, CATALOG.filter((c) => c.turned).map((c) => c.category));
}

/** How long a press must last to count as holding. */
const HOLD = 450;

const read = async (source: string) =>
  source.startsWith("store:") ? drawing(source.slice(6)) : (await fetch(source)).text();

const address = (stored: string) =>
  stored.startsWith("data:") ? stored : `data:image/svg+xml;charset=utf-8,${encodeURIComponent(stored)}`;

/** Puts a drawing in a picture, once it is near enough to be seen. */
function picture(source: string, alt: string): HTMLImageElement {
  const image = h("img", { alt, draggable: false });
  const load = async () => {
    image.src = source.startsWith("store:")
      ? address(await read(source))
      : source;
  };
  const watch = new IntersectionObserver((seen) => {
    if (!seen.some((entry) => entry.isIntersecting)) return;
    watch.disconnect();
    void load();
  });
  watch.observe(image);
  return image;
}

const SIZE = "flare.artSize";
const COLORING = "flare.artColoring";

const ownName = (path: string) => path.slice(path.indexOf("/") + 1).replace(/\.\w+$/, "");

export function setUpLibrary(
  list: HTMLElement,
  stage: HTMLElement,
  place: Place,
  canvas: () => { width: number; height: number } | undefined,
  /** Told where a piece is being dragged over the canvas, or null. */
  over: (at: { x: number; y: number } | null) => void,
) {
  const search = h("input", { type: "text", placeholder: t("Search clipart") });
  /** The buttons: what the repository lists, and any folder it does not. */
  const all = (): [string, string][] => {
    const listed: [string, string][] = CATALOG.filter((c) => !!c.coloring === coloring)
      .map((c) => [c.category, shortName(c, language())]);
    const others: [string, string][] = [...new Set(PIECES.map((p) => p.category))]
      .filter((id) => !coloring && !CATALOG.some((c) => c.category === id))
      .map((id) => [id, t(id[0].toUpperCase() + id.slice(1))]);
    return [["", t("All")], ["mine", t("Mine")], ...listed, ...others];
  };
  let chosen = "";
  // Painted clipart or pages to colour in. The choice is offered once there are both.
  let coloring = localStorage.getItem(COLORING) === "yes";
  const modes = ([[false, t("Colour")], [true, t("Colouring")]] as const).map(([lines, name]) => {
    const button = h("button", { textContent: name });
    button.onclick = () => {
      coloring = lines;
      localStorage.setItem(COLORING, lines ? "yes" : "no");
      choose("");
    };
    return [lines, button] as const;
  });
  const kinds = h("div", { className: "chips", id: "art-kinds" }, ...modes.map(([, button]) => button));
  // The categories stay out of the way until asked for.
  const chips = h("div", { className: "chips", hidden: true });
  const current = h("button", { className: "category" });
  const open = (yes: boolean) => {
    chips.hidden = !yes;
    current.setAttribute("aria-expanded", String(yes));
  };
  current.onclick = () => open(chips.hidden === true);
  open(false);
  const choose = (id: string) => {
    chosen = id;
    open(false);
    show();
  };
  const grid = h("div", { id: "art-grid" });
  // How large the pictures are shown, to make out what each piece is.
  const size = h("input", { type: "range", min: "56", max: "220", step: "4", title: t("Picture size") });
  size.value = localStorage.getItem(SIZE) ?? "72";
  const resize = () => document.documentElement.style.setProperty("--art", `${size.value}px`);
  size.addEventListener("input", () => {
    resize();
    localStorage.setItem(SIZE, size.value);
  });
  resize();
  const fetching = h("button", { id: "art-download", textContent: t("Download clipart") });
  const said = h("span", { className: "hint" });
  fetching.onclick = async () => {
    fetching.disabled = true;
    try {
      const count = await download((at, of) => (said.textContent = t("Downloading {at} of {of}…", { at: at + 1, of })));
      await refresh();
      show();
      said.textContent = count ? t("Clipart downloaded.") : t("Your clipart is up to date.");
    } catch {
      said.textContent = t("Could not download. Check the internet connection and try again.");
    }
    fetching.disabled = false;
  };
  list.replaceChildren(
    h("div", { className: "row" }, search),
    h("div", { className: "row" }, fetching, said),
    kinds,
    current,
    chips,
    h("label", { className: "art-size" }, h("span", {}, t("Picture size")), size),
    grid,
  );
  search.addEventListener("input", () => show());

  let views: HTMLElement | null = null;
  const closeViews = () => {
    views?.remove();
    views = null;
  };
  addEventListener("pointerdown", (e) => {
    if (views && e.target instanceof Node && !views.contains(e.target)) closeViews();
  });

  async function put(name: string, source: () => Promise<string>, at?: { x: number; y: number }, scene = false) {
    const size = canvas();
    const svg = await source();
    // A scene is a background: it covers the canvas and goes behind.
    if (scene && size) place(covering(svg, size.width, size.height), name, undefined, true);
    else place(svg, name, at);
  }

  /** The row of a piece's views, beside the one held. */
  function offer(piece: Piece, button: HTMLElement) {
    closeViews();
    views = h(
      "div",
      { className: "views-popup" },
      ...piece.views.map(([view, url]) => {
        const image = picture(url, view);
        return h("button", {
          className: "art",
          onclick: () => {
            closeViews();
            void put(t(piece.name), () => read(url));
          },
        }, image);
      }),
    );
    document.body.append(views);
    const box = button.getBoundingClientRect();
    views.style.left = `${Math.max(4, Math.min(box.left, innerWidth - views.offsetWidth - 8))}px`;
    views.style.top = `${Math.max(4, box.top - views.offsetHeight - 4)}px`;
  }

  function item(name: string, url: string, source: () => Promise<string>, more?: { piece?: Piece; remove?: () => void }) {
    const scene = CATALOG.some((c) => c.category === more?.piece?.category && c.scene);
    const button = h("button", { className: "art", title: name }, picture(url, name));
    const several = (more?.piece?.views.length ?? 0) > 1;
    button.classList.toggle("several", several);
    // Pointer events rather than drag and drop, which the Windows web view keeps for files.
    button.addEventListener("pointerdown", (down) => {
      if (down.button !== 0) return;
      button.setPointerCapture(down.pointerId);
      let held = false;
      const timer = several
        ? setTimeout(() => {
            held = true;
            offer(more!.piece!, button);
          }, HOLD)
        : undefined;
      // A faint copy follows the pointer once it moves, and then the views stay shut.
      let ghost: HTMLImageElement | null = null;
      const move = (at: PointerEvent) => {
        if (held) return;
        if (!ghost && Math.hypot(at.clientX - down.clientX, at.clientY - down.clientY) < 6) return;
        clearTimeout(timer);
        if (!ghost) {
          ghost = h("img", { className: "art-ghost", src: button.querySelector("img")?.src ?? "" });
          document.body.append(ghost);
        }
        ghost.style.left = `${at.clientX}px`;
        ghost.style.top = `${at.clientY}px`;
        const under = document.elementFromPoint(at.clientX, at.clientY);
        over(under && stage.contains(under) ? { x: at.clientX, y: at.clientY } : null);
      };
      const end = () => {
        button.removeEventListener("pointermove", move);
        ghost?.remove();
        ghost = null;
        over(null);
      };
      button.addEventListener("pointermove", move);
      button.addEventListener(
        "pointerup",
        (up) => {
          clearTimeout(timer);
          end();
          if (held) return;
          const over = document.elementFromPoint(up.clientX, up.clientY);
          if (over && button.contains(over)) void put(name, source, undefined, scene);
          else if (over && stage.contains(over)) void put(name, source, { x: up.clientX, y: up.clientY }, scene);
        },
        { once: true },
      );
      button.addEventListener(
        "pointercancel",
        () => {
          clearTimeout(timer);
          end();
        },
        { once: true },
      );
    });
    const remove = more?.remove;
    if (remove || several) {
      button.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        if (remove) popup(e.clientX, e.clientY, [[t("Remove from library"), remove]]);
        else offer(more!.piece!, button);
      });
    }
    return button;
  }

  function show() {
    const both = CATALOG.some((c) => c.coloring);
    if (!both) coloring = false;
    kinds.hidden = !both;
    for (const [lines, button] of modes) button.setAttribute("aria-pressed", String(lines === coloring));
    const here = PIECES.filter((p) => isColoring(CATALOG, p.category) === coloring);
    // Only categories that have something in them.
    chips.replaceChildren(
      ...all()
        .filter(([id]) => id === "" || id === "mine" || here.some((p) => p.category === id))
        .map(([id, name]) => {
          const b = h("button", { textContent: name, onclick: () => choose(id) });
          b.setAttribute("aria-pressed", String(id === chosen));
          return b;
        }),
    );
    current.textContent = `${all().find(([id]) => id === chosen)?.[1] ?? t("All")} ▾`;
    const words = search.value.trim().toLowerCase();
    const matches = (name: string) => name.toLowerCase().includes(words);
    const own = chosen === "" || chosen === "mine" ? OWN.filter((path) => matches(ownName(path))) : [];
    grid.replaceChildren(
      ...own.map((path) =>
        item(ownName(path), `store:${path}`, () => read(`store:${path}`), {
          remove: () => void removePiece(path).then(refresh).then(show),
        }),
      ),
      ...here.filter((p) => (chosen === "" || chosen === p.category) && matches(t(p.name))).map((p) =>
        item(t(p.name), p.views[0][1], () => read(p.views[0][1]), { piece: p }),
      ),
    );
  }
  show();
  // Pieces an earlier version kept inside the app become files.
  const moveEarlier = async () => {
    for (const piece of earlierPieces().reverse()) await keepPiece(piece.name, piece.svg);
    localStorage.removeItem("flare.clipart");
  };
  void moveEarlier().then(refresh).then(() => {
    if (PIECES.length) fetching.textContent = t("Update clipart");
    show();
  });
  /** Adds a piece of the person's own. */
  return async (name: string, svg: string) => {
    await keepPiece(name, svg);
    await refresh();
    show();
  };
}
