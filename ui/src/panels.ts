// Where the side panels sit: their order, which are hidden, which side and how wide.

import { t } from "./i18n.ts";
import { ask, popup, type Field } from "./dialogs";
import { h } from "./dom";
import { type Arrangement, move, PANELS, tidy } from "./panel-order";

const STORE = "flare.panels";

function saved(): Arrangement {
  try {
    return tidy(JSON.parse(localStorage.getItem(STORE) ?? "{}") as Partial<Arrangement>);
  } catch {
    return tidy({});
  }
}

function show(a: Arrangement) {
  const panel = document.getElementById("panel")!;
  panel.style.width = `${a.width}px`;
  document.getElementById("middle")!.classList.toggle("panel-left", a.side === "left");
  for (const [id, name] of PANELS) {
    const section = document.getElementById(id)!;
    section.style.order = String(a.order.indexOf(id));
    section.classList.toggle("hidden-panel", a.hidden.includes(id));
    const at = a.hidden.includes(id) ? undefined : a.floating[id];
    const window = document.getElementById(`float-${id}`);
    if (at) {
      const box = window ?? floatingWindow(id, name);
      // Its title bar must stay where it can be reached.
      box.style.left = `${Math.min(at.x, innerWidth - 60)}px`;
      box.style.top = `${Math.min(at.y, innerHeight - 40)}px`;
      if (section.parentElement !== box) box.append(section);
    } else if (window) {
      panel.append(section);
      window.remove();
    }
  }
}

/** A window inside Flare's own, holding one panel. Drag its title to move it. */
function floatingWindow(id: string, name: string): HTMLElement {
  const dock = h("button", { textContent: t("Dock"), title: t("Put it back with the other panels") });
  const title = h("div", { className: "float-title" }, h("span", {}, name), dock);
  const box = h("div", { id: `float-${id}`, className: "floating-panel" }, title);
  dock.addEventListener("click", () => {
    const now = saved();
    delete now.floating[id];
    keep(now);
  });
  title.addEventListener("pointerdown", (down) => {
    if (down.target === dock) return;
    title.setPointerCapture(down.pointerId);
    const from = box.getBoundingClientRect();
    const drag = (e: PointerEvent) => {
      const now = saved();
      now.floating[id] = { x: from.left + e.clientX - down.clientX, y: from.top + e.clientY - down.clientY };
      keep(tidy(now));
    };
    title.addEventListener("pointermove", drag);
    title.addEventListener("lostpointercapture", () => title.removeEventListener("pointermove", drag), { once: true });
  });
  document.body.append(box);
  return box;
}

/** Takes a panel out of the side bar, or puts it back. */
function setFloating(id: string, floating: boolean) {
  const now = saved();
  if (floating) now.floating[id] ??= { x: Math.max(0, innerWidth - now.width - 340), y: 80 };
  else delete now.floating[id];
  keep(now);
}

function keep(a: Arrangement) {
  localStorage.setItem(STORE, JSON.stringify(a));
  show(a);
}

/** Restores the panels and adds the edge that resizes them. */
export function setUpPanels() {
  show(saved());
  // Right-clicking a panel's heading floats it.
  for (const [id, name] of PANELS) {
    document.getElementById(id)!.addEventListener("contextmenu", (e) => {
      if (!(e.target instanceof Element) || !e.target.closest("h3, summary")) return;
      e.preventDefault();
      const floating = id in saved().floating;
      popup(e.clientX, e.clientY, [[floating ? t("Dock {name}", { name }) : t("Float {name}", { name }), () => setFloating(id, !floating)]]);
    });
  }
  const grip = h("div", { id: "panel-grip", title: t("Drag to resize the panels") });
  document.getElementById("panel")!.before(grip);
  grip.addEventListener("pointerdown", (down) => {
    const from = saved();
    grip.setPointerCapture(down.pointerId);
    const drag = (e: PointerEvent) => {
      const by = from.side === "left" ? e.clientX - down.clientX : down.clientX - e.clientX;
      keep(tidy({ ...from, width: from.width + by }));
    };
    grip.addEventListener("pointermove", drag);
    grip.addEventListener("lostpointercapture", () => grip.removeEventListener("pointermove", drag), { once: true });
  });
}

export async function arrangePanels() {
  const now = saved();
  const places: [string, string][] = [
    ...PANELS.map((_, i) => [String(i), t("Position {number}", { number: i + 1 })] as [string, string]),
    ["floating", t("Floating")],
    ["hidden", t("Hidden")],
  ];
  const fields: Field[] = [
    { key: "side", label: t("Side"), value: now.side, options: [["right", t("Right")], ["left", t("Left")]] },
    ...PANELS.map(([id, name]) => ({
      key: id,
      label: name,
      value: now.hidden.includes(id) ? "hidden" : id in now.floating ? "floating" : String(now.order.indexOf(id)),
      options: places,
    })),
  ];
  const answer = await ask(t("Panels"), fields, t("Apply"));
  if (!answer) return;
  // Panels whose position was changed take it; the rest close up around them.
  let order = now.order;
  for (const [id] of PANELS) {
    const to = Number(answer[id]);
    if (Number.isInteger(to) && to !== now.order.indexOf(id)) order = move(order, id, to);
  }
  const hidden = PANELS.map(([id]) => id).filter((id) => answer[id] === "hidden");
  const floating = Object.fromEntries(
    PANELS.map(([id]) => id)
      .filter((id) => answer[id] === "floating")
      .map((id, i) => [id, now.floating[id] ?? { x: 60 + i * 40, y: 80 + i * 40 }]),
  );
  keep(tidy({ ...now, side: answer.side as Arrangement["side"], order, hidden, floating }));
}
