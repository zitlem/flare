// What the engine reports about a document. Mirrors crates/edit/src/state.rs.

export type Color = [number, number, number, number];
export type Point = { x: number; y: number };
export type Stop = { offset: number; color: Color };
export type Paint =
  | { type: "solid"; color: Color }
  | { type: "linear" | "radial"; from: Point; to: Point; stops: Stop[] };

export type TextSpec = {
  text: string;
  font: string;
  weight: number;
  italic: boolean;
  size: number;
  line_height: number;
  spacing: number;
  align: "left" | "center" | "right";
  width: number | null;
  measured: [number, number];
};

export type EditText = {
  id: number;
  spec: TextSpec;
  transform: [number, number, number, number, number, number];
  color: Color;
};

export type Selection = {
  count: number;
  kind: string;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  angle: number;
  opacity: number;
  radius: number | null;
  sides: number | null;
  points: number | null;
  inner: number | null;
  painted: boolean;
  fill: Paint | null;
  stroke: Paint | null;
  strokeWidth: number;
  text: TextSpec | null;
};

export type LayerRow = {
  id: number;
  parent: number | null;
  index: number;
  depth: number;
  name: string;
  kind: string;
  visible: boolean;
  locked: boolean;
  selected: boolean;
  active: boolean;
  outline: string | null;
  viewBox: [number, number, number, number] | null;
  color: Color | null;
};

export type State = {
  tool: string;
  revision: number;
  width: number;
  height: number;
  background: Color;
  selection: Selection | null;
  fill: Paint | null;
  stroke: Paint | null;
  strokeWidth: number;
  layers: LayerRow[] | null;
  history: string[] | null;
  historyAt: number;
  grid: number;
  showGrid: boolean;
  snapGrid: boolean;
  snap: boolean;
  font: string;
  textSize: number;
  editText: EditText | null;
  dragging: boolean;
};

export type Command = { cmd: string; [key: string]: unknown };
