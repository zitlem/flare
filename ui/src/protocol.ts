// Messages between the interface and the drawing worker.

export type Frame = {
  type: "render";
  /** The document to draw; 0 draws only the empty area. */
  id: number;
  /** Canvas size in device pixels. */
  width: number;
  height: number;
  /** Device pixel = document pixel * scale + (tx, ty). */
  scale: number;
  tx: number;
  ty: number;
};

export type ToWorker =
  | { type: "init"; canvas: OffscreenCanvas }
  | { type: "open"; id: number; width: number; height: number; sampleObjects: number }
  | { type: "close"; id: number }
  | Frame;

export type FromWorker =
  | { type: "drawn"; objects: number; ms: number }
  | { type: "failed"; message: string };
