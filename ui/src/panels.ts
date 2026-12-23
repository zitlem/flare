// Where the side panels sit: their order, which are hidden, which side and how wide.

import { t } from "./i18n.ts";
import { ask, popup, type Field } from "./dialogs";
import { h } from "./dom";
import { type Arrangement, move, PANELS, TABBED, tidy } from "./panel-order";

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
  showLayout(a, panel);
}

/** Tabs, and the whole side bar docked or floating. */
function showLayout(a: Arrangement, panel: HTMLElement) {
  panel.classList.toggle("loose", a.loose);
  document.getElementById("middle")!.classList.toggle("panel-loose", a.loose);
  // Without a place of its own it keeps to the right edge.
  panel.style.left = a.loose && a.at ? `${Math.min(a.at.x, innerWidth - 80)}px` : "";
  panel.style.top = a.loose && a.at ? `${Math.min(a.at.y, innerHeight - 80)}px` : "";
  panel.style.right = a.loose && !a.at ? "14px" : "";

  const here = a.order.filter((id) => TABBED.includes(id) && !a.hidden.includes(id) && !(id in a.floating));
  const tab = here.includes(a.tab) ? a.tab : here[0];
  for (const id of TABBED) {
    const section = document.getElementById(id)!;
    section.classList.toggle("off-tab", a.tabs && here.includes(id) && id !== tab);
    // A tab shows what it holds, so it has nothing to open.
    if (a.tabs && id === tab && section instanceof HTMLDetailsElement) section.open = true;
    section.classList.toggle("on-tab", a.tabs && id === tab);
  }

  const strip = document.getElementById("panel-tabs")!;
  strip.hidden = !a.tabs;
  strip.replaceChildren(
    ...here.map((id) => {
      const name = PANELS.find(([other]) => other === id)![1];
      const button = h("button", { textContent: name, onclick: () => keep({ ...saved(), tab: id }) });
      button.setAttribute("aria-selected", String(id === tab));
      return button;
    }),
  );
  document.getElementById("panel-tabs-toggle")!.setAttribute("aria-pressed", String(a.tabs));
  const float = document.getElementById("panel-float")!;
  float.textContent = a.loose ? t("Dock") : t("Float");
  float.title = a.loose ? t("Put the panels back at the side") : t("Float the panels over the drawing");
}

/** The row at the top of the side bar. Drag it to move floating panels. */
function panelBar(panel: HTMLElement) {
  const tabs = h("button", { id: "panel-tabs-toggle", textContent: t("Tabs"), title: t("Show the panels as tabs") });
  tabs.onclick = () => {
    const now = saved();
    keep({ ...now, tabs: !now.tabs });
  };
  const float = h("button", { id: "panel-float" });
  float.onclick = () => {
    const now = saved();
    keep({ ...now, loose: !now.loose, at: null });
  };
  const bar = h("div", { id: "panel-bar" }, h("span", {}), tabs, float);
  bar.addEventListener("pointerdown", (down) => {
    if (!saved().loose || (down.target as Element).closest("button")) return;
    bar.setPointerCapture(down.pointerId);
    const from = panel.getBoundingClientRect();
    const drag = (e: PointerEvent) =>
      keep(tidy({ ...saved(), at: { x: from.left + e.clientX - down.clientX, y: from.top + e.clientY - down.clientY } }));
    bar.addEventListener("pointermove", drag);
    bar.addEventListener("lostpointercapture", () => bar.removeEventListener("pointermove", drag), { once: true });
  });
  panel.prepend(bar, h("div", { id: "panel-tabs" }));
}

/** The heading that opens and closes a section: one in its first line. */
function headingOf(section: Element): HTMLElement | null {
  const first = section.firstElementChild;
  if (!first) return null;
  return first.matches("h3") ? (first as HTMLElement) : first.querySelector("h3");
}

const keyOf = (heading: HTMLElement) => heading.dataset.key ?? heading.textContent ?? "";

/** Closes up the sections that were left closed. The panels are rebuilt often. */
function closeSections() {
  const closed = saved().collapsed;
  for (const section of document.querySelectorAll("#panel section, .floating-panel section")) {
    const heading = headingOf(section);
    if (heading) section.classList.toggle("collapsed", closed.includes(keyOf(heading)));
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
  panelBar(document.getElementById("panel")!);
  show(saved());
  new MutationObserver(closeSections).observe(document.getElementById("properties")!, { childList: true });
  // Clicking a section's heading closes it up or opens it.
  document.addEventListener("click", (e) => {
    const heading = e.target instanceof Element ? e.target.closest<HTMLElement>("#panel h3, .floating-panel h3") : null;
    const section = heading?.closest("section");
    if (!heading || !section || headingOf(section) !== heading) return;
    const now = saved();
    const key = keyOf(heading);
    const collapsed = now.collapsed.includes(key) ? now.collapsed.filter((k) => k !== key) : [...now.collapsed, key];
    keep({ ...now, collapsed });
    closeSections();
  });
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
    { key: "loose", label: t("Docking"), value: now.loose ? "yes" : "no", options: [["no", t("Docked")], ["yes", t("Floating")]] },
    { key: "tabs", label: t("Layout"), value: now.tabs ? "yes" : "no", options: [["no", t("Stacked")], ["yes", t("Tabs")]] },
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
  keep(tidy({ ...now, side: answer.side as Arrangement["side"], loose: answer.loose === "yes", at: null, tabs: answer.tabs === "yes", order, hidden, floating }));
}
