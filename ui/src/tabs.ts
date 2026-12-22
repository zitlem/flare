// Which drawings are open and which one is in front.

export type Tabs<T extends { id: number }> = { items: T[]; active: number | null };

export function add<T extends { id: number }>(tabs: Tabs<T>, item: T): Tabs<T> {
  return { items: [...tabs.items, item], active: item.id };
}

/** Closing the front tab brings the one to its right forward, or else the one to its left. */
export function close<T extends { id: number }>(tabs: Tabs<T>, id: number): Tabs<T> {
  const at = tabs.items.findIndex((t) => t.id === id);
  if (at < 0) return tabs;
  const items = tabs.items.filter((t) => t.id !== id);
  if (tabs.active !== id) return { items, active: tabs.active };
  return { items, active: (items[at] ?? items[at - 1])?.id ?? null };
}

/** The tab after (1) or before (-1) the front one, wrapping around. */
export function turn<T extends { id: number }>(tabs: Tabs<T>, direction: 1 | -1): Tabs<T> {
  const n = tabs.items.length;
  const at = tabs.items.findIndex((t) => t.id === tabs.active);
  if (at < 0) return tabs;
  return { items: tabs.items, active: tabs.items[(at + direction + n) % n].id };
}
