// Messages between the interface and the worker that holds the engine.

export type Render = {
  /** The document to draw; 0 draws only the empty area. */
  id: number;
  /** Canvas size in device pixels. */
  width: number;
  height: number;
  /** Device pixel = document pixel * scale + (tx, ty). */
  scale: number;
  tx: number;
  ty: number;
  ratio: number;
  dark: boolean;
  pixelPreview: boolean;
};

export type ToWorker =
  | { type: "init"; canvas: OffscreenCanvas }
  | { type: "call"; seq: number; method: string; args: unknown[]; state: number | null }
  | { type: "render"; frame: Render };

export type FromWorker =
  | { type: "drawn"; objects: number; ms: number }
  | { type: "reply"; seq: number; result?: unknown; error?: string; state?: { id: number; json: string } }
  | { type: "failed"; message: string };
