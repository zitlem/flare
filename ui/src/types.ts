// What the engine reports about a document. Mirrors crates/edit/src/state.rs.

export type Color = [number, number, number, number];
export type Point = { x: number; y: number };
export type Stop = { offset: number; color: Color };
export type Paint =
  | { type: "solid"; color: Color }
  | { type: "pattern"; image: number; scale: number }
  | { type: "linear" | "radial"; from: Point; to: Point; stops: Stop[] }
  | { type: "shaped"; shape: string; from: Point; to: Point; cross: number; stops: Stop[] };

export type TextSpec = {
  text: string;
  font: string;
  weight: number;
  italic: boolean;
  size: number;
  line_height: number;
  spacing: number;
  align: "left" | "center" | "right" | "justify";
  underline: boolean;
  width: number | null;
  measured: [number, number];
  options: { noKerning: boolean; leading: number | null; vertical: string; smoothing: string };
};

export type EditText = {
  id: number;
  spec: TextSpec;
  transform: [number, number, number, number, number, number];
  color: Color;
};

export type Line = {
  dash: [number, number] | null;
  cap: "butt" | "round" | "square";
  join: "miter" | "round" | "bevel";
  align: "center" | "inside" | "outside";
  start_arrow: boolean;
  end_arrow: boolean;
  width: number;
  texture: { kind: string; amount: number } | null;
  soft: number;
  tip: { tip: string; spacing: number; scatter: number; angle: number; picture: number | null } | null;
};

export type Effect =
  | { type: "shadow"; dx: number; dy: number; blur: number; color: Color; spread?: number }
  | { type: "glow"; blur: number; color: Color; spread?: number }
  | { type: "blur"; radius: number }
  | { type: "innerShadow"; dx: number; dy: number; blur: number; color: Color }
  | { type: "bevel"; width: number; strength: number; angle: number }
  | { type: "adjust"; brightness: number; contrast: number; saturation: number }
  | { type: "outerBevel"; width: number; strength: number; angle: number; color: Color }
  | { type: "emboss"; width: number; strength: number; angle: number; inset: boolean }
  | { type: "solidShadow"; angle: number; distance: number; color: Color }
  | { type: "invert" | "autoLevels" | "convertToAlpha" | "findEdges" }
  | { type: "hueSaturation"; hue: number; saturation: number; lightness: number; colorize: boolean }
  | { type: "levels"; rgb: Tones; red: Tones; green: Tones; blue: Tones }
  | { type: "curves"; rgb: [number, number][]; red: [number, number][]; green: [number, number][]; blue: [number, number][] }
  | { type: "colorFill"; color: Color; blend: string }
  | { type: "motionBlur"; distance: number; angle: number }
  | { type: "radialBlur" | "zoomBlur"; amount: number }
  | { type: "sharpen"; amount: number; radius: number; threshold: number }
  | { type: "noise"; amount: number; color: boolean }
  | { type: "outline"; width: number; position: "inside" | "center" | "outside"; color: Color }
  | { type: "gradientOverlay"; from: Color; to: Color; angle: number; blend: string }
  | { type: "patternOverlay"; texture: string; amount: number }
  | { type: "satin"; color: Color; distance: number; blur: number; angle: number };

export type Tones = { low: number; high: number; gamma: number; outLow: number; outHigh: number };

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
  button: { link: string; alt: string; target: string } | null;
  auto: [string, [number, number, number, number]] | null;
  painted: boolean;
  fill: Paint | null;
  stroke: Paint | null;
  strokeWidth: number;
  line: Line | null;
  blend: string;
  effects: Effect[];
  text: TextSpec | null;
  styleId: number | null;
  nine: [number, number, number, number] | null;
  hasMask: boolean;
  paintingMask: boolean;
  holder: Holder | null;
};

export type SheetLayout = {
  margin: number;
  gap: number;
  shape: "rectangle" | "rounded" | "circle";
  columns: number;
  rows: number;
  cellWidth: number;
  cellHeight: number;
};

export type Holder =
  | { type: "slot"; width: number; height: number; shape: string; fit: "fit" | "fill" }
  | { type: "sheet"; width: number; height: number; layout: SheetLayout };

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

export type SliceRow = {
  name: string;
  width: number;
  height: number;
  link: string;
  alt: string;
  target: string;
  hotspot: boolean;
  over: number | null;
  optimize: Optimize | null;
};

export type State = {
  tool: string;
  revision: number;
  width: number;
  height: number;
  background: Color;
  ppi: number;
  pages: string[];
  page: number;
  master: boolean;
  states: number;
  state: number;
  delay: number;
  onion: boolean;
  symbols: [number, string][];
  styles: [number, string][];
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
  brushSize: number;
  brushSoft: number;
  autoShape: string;
  nextSides: number;
  nextPoints: number;
  hardness: number;
  tolerance: number;
  reshapeSize: number;
  retouch: string;
  strength: number;
  heal: boolean;
  pixelSelection: boolean;
  ants: number[][];
  slices: SliceRow[];
  measures: { from: [number, number]; to: [number, number]; value: number }[];
};

/** Mirrors crates/model/src/optimize.rs. */
export type Optimize = {
  /** An animation plays through once instead of over and over. */
  once?: boolean;
  format: string;
  quality: number;
  colors: number;
  dither: number;
  transparency: "none" | "index" | "alpha";
  matte: Color;
};

export type Command = { cmd: string; [key: string]: unknown };
