// Where the side panels sit: their order, which are hidden, which side and how wide.

import { ask, type Field } from "./dialogs";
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
  for (const [id] of PANELS) {
    const section = document.getElementById(id)!;
    section.style.order = String(a.order.indexOf(id));
    section.classList.toggle("hidden-panel", a.hidden.includes(id));
  }
}

function keep(a: Arrangement) {
  localStorage.setItem(STORE, JSON.stringify(a));
  show(a);
}

/** Restores the panels and adds the edge that resizes them. */
export function setUpPanels() {
  show(saved());
  const grip = h("div", { id: "panel-grip", title: "Drag to resize the panels" });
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
  const places: [string, string][] = [...PANELS.map((_, i) => [String(i), `Position ${i + 1}`] as [string, string]), ["hidden", "Hidden"]];
  const fields: Field[] = [
    { key: "side", label: "Side", value: now.side, options: [["right", "Right"], ["left", "Left"]] },
    ...PANELS.map(([id, name]) => ({
      key: id,
      label: name,
      value: now.hidden.includes(id) ? "hidden" : String(now.order.indexOf(id)),
      options: places,
    })),
  ];
  const answer = await ask("Panels", fields, "Apply");
  if (!answer) return;
  // Panels whose position was changed take it; the rest close up around them.
  let order = now.order;
  for (const [id] of PANELS) {
    const to = Number(answer[id]);
    if (answer[id] !== "hidden" && to !== now.order.indexOf(id)) order = move(order, id, to);
  }
  const hidden = PANELS.map(([id]) => id).filter((id) => answer[id] === "hidden");
  keep(tidy({ ...now, side: answer.side as Arrangement["side"], order, hidden }));
}
