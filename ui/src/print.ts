// Printing: the pages are drawn into an area that only the printer sees, then the system's
// print window opens.

import { h } from "./dom.ts";

export type PrintPage = { index: number; width: number; height: number; ppi: number };

/** Sharp enough for paper, without exceeding what can be drawn. */
export function printScale(page: PrintPage): number {
  const wanted = 300 / Math.max(1, page.ppi);
  const byArea = Math.sqrt(40_000_000 / (page.width * page.height));
  const bySide = 16_000 / Math.max(page.width, page.height);
  return Math.max(0.01, Math.min(4, wanted, byArea, bySide));
}

/** The CSS width that prints a page at its own size. */
export const printedWidth = (page: PrintPage) => `${(page.width / Math.max(1, page.ppi)).toFixed(4)}in`;

export async function print(
  pages: PrintPage[],
  fit: boolean,
  picture: (page: PrintPage, scale: number) => Promise<Uint8Array>,
) {
  document.getElementById("print-area")?.remove();
  const area = h("div", { id: "print-area" });
  for (const page of pages) {
    const bitmap = await createImageBitmap(new Blob([(await picture(page, printScale(page))) as BlobPart]));
    // A canvas, not an image: the window's security policy allows no made-up addresses.
    const canvas = h("canvas", { width: bitmap.width, height: bitmap.height });
    canvas.getContext("2d")!.drawImage(bitmap, 0, 0);
    if (!fit) canvas.style.width = printedWidth(page);
    area.append(h("div", { className: "sheet" }, canvas));
  }
  document.body.append(area);
  window.print();
}
