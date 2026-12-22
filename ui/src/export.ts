// The export dialog: format, scale and quality, with a picture of the result and its size.

import { h, select } from "./dom";

export type Exported = { extension: string; scale: number; quality: number; bytes: Uint8Array };

type Make = (format: string, scale: number, quality: number) => Promise<Uint8Array>;

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function askExport(formats: [string, string][], make: Make): Promise<Exported | null> {
  const format = select(formats, formats[0][0], () => void update());
  const scale = h("input", { type: "number", value: "1", min: "0.1", max: "10", step: "any" });
  const quality = h("input", { type: "number", value: "90", min: "1", max: "100" });
  const size = h("span", {}, "…");
  const preview = h("canvas", { className: "preview" });
  let latest: Exported | null = null;
  let turn = 0;

  async function update() {
    const extension = format.value;
    // SVG has no pixels to multiply.
    const k = extension === "svg" ? 1 : Math.min(10, Math.max(0.1, Number(scale.value) || 1));
    const q = Math.round(Math.min(100, Math.max(1, Number(quality.value) || 90)));
    const mine = ++turn;
    size.textContent = "…";
    latest = null;
    try {
      const bytes = await make(extension, k, q);
      if (mine !== turn) return;
      latest = { extension, scale: k, quality: q, bytes };
      size.textContent = fileSize(bytes.length);
      preview.hidden = extension === "svg";
      if (preview.hidden) return;
      const picture = await createImageBitmap(new Blob([bytes as BlobPart]));
      if (mine !== turn) return;
      preview.width = picture.width;
      preview.height = picture.height;
      preview.getContext("2d")!.drawImage(picture, 0, 0);
      size.textContent += ` · ${picture.width} × ${picture.height}`;
    } catch (error) {
      if (mine === turn) size.textContent = String(error);
    }
  }
  scale.addEventListener("change", () => void update());
  quality.addEventListener("change", () => void update());

  const field = (label: string, input: Node) => h("label", { className: "field" }, h("span", {}, label), input);
  const dialog = h(
    "dialog",
    {},
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, "Export"),
      preview,
      field("Format", format),
      field("Scale", scale),
      field("JPEG quality", quality),
      field("File", size),
      h(
        "div",
        { className: "row end" },
        h("button", { value: "cancel", formNoValidate: true }, "Cancel"),
        h("button", { value: "ok", className: "primary" }, "Export…"),
      ),
    ),
  );
  document.body.append(dialog);
  dialog.showModal();
  void update();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(dialog.returnValue === "ok" ? latest : null);
    });
  });
}
