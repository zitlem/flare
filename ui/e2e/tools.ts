// How each toolbar tool is tried in the app tests: what is on the drawing first, and the
// points dragged through. A test fails for a tool that is not here.

export type Gesture = {
  /** What to draw or place beforehand. */
  setup: "empty" | "shape" | "text" | "picture";
  points?: [number, number][];
  double?: boolean;
  /** Tools the window handles itself, which pointer events do not reach. */
  skip?: string;
};

const across: [number, number][] = [[100, 100], [200, 180], [300, 250]];
const inside: [number, number][] = [[150, 150], [220, 200]];

export const GESTURES: Record<string, Gesture> = {
  select: { setup: "shape", points: inside },
  points: { setup: "shape", points: [[100, 100], [80, 90]] },
  distort: { setup: "shape", points: [[100, 100], [70, 60]] },
  crop: { setup: "picture", points: [[100, 100], [160, 140]] },
  marquee: { setup: "picture", points: across },
  ovalMarquee: { setup: "picture", points: across },
  lasso: { setup: "picture", points: across },
  polygonLasso: { setup: "picture", points: [[120, 120]] },
  wand: { setup: "picture", points: [[150, 150]] },
  paint: { setup: "picture", points: across },
  eraser: { setup: "picture", points: across },
  clone: { setup: "picture", points: across },
  retouch: { setup: "picture", points: across },
  line: { setup: "empty", points: across },
  pen: { setup: "empty", points: [[100, 100]] },
  pencil: { setup: "empty", points: across },
  brush: { setup: "empty", points: across },
  rect: { setup: "empty", points: across },
  ellipse: { setup: "empty", points: across },
  polygon: { setup: "empty", points: across },
  star: { setup: "empty", points: across },
  autoShape: { setup: "empty", points: across },
  text: { setup: "empty", points: [[120, 120]] },
  reshape: { setup: "shape", points: [[200, 100], [200, 60]] },
  knife: { setup: "shape", points: [[50, 50], [350, 300]] },
  slice: { setup: "shape", points: across },
  eyedropper: { setup: "shape", skip: "picks a colour in the window" },
  bucket: { setup: "shape", points: [[150, 150]] },
  gradient: { setup: "shape", points: across },
  hand: { setup: "empty", skip: "moves the view" },
  zoom: { setup: "empty", skip: "changes the view" },
};
