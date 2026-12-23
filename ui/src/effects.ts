// The live effects: what a new one starts as and which settings the panel shows.

import type { Color, Effect } from "./types";

export type Field =
  | { key: string; label: string; scale?: number }
  | { key: string; label: string; check: true };

export type Tones = { low: number; high: number; gamma: number; outLow: number; outHigh: number };

const tones = (): Tones => ({ low: 0, high: 255, gamma: 1, outLow: 0, outHigh: 255 });
const straight = (): [number, number][] => [[0, 0], [255, 255]];
const black = (alpha: number): Color => [0, 0, 0, alpha];

type Kind = { label: string; start: () => Effect; fields: Field[] };

const direction: Field[] = [{ key: "angle", label: "Light angle" }];
const percent = (key: string, label: string): Field => ({ key, label: `${label} %`, scale: 100 });

export const EFFECTS: Record<Effect["type"], Kind> = {
  shadow: {
    label: "Drop shadow",
    start: () => ({ type: "shadow", dx: 6, dy: 6, blur: 4, color: black(128), spread: 0 }),
    fields: [{ key: "dx", label: "X" }, { key: "dy", label: "Y" }, { key: "blur", label: "Blur" }, { key: "spread", label: "Spread" }],
  },
  glow: {
    label: "Glow",
    start: () => ({ type: "glow", blur: 8, color: [255, 200, 40, 255], spread: 0 }),
    fields: [{ key: "blur", label: "Blur" }, { key: "spread", label: "Spread" }],
  },
  blur: { label: "Gaussian blur", start: () => ({ type: "blur", radius: 4 }), fields: [{ key: "radius", label: "Radius" }] },
  innerShadow: {
    label: "Inner shadow",
    start: () => ({ type: "innerShadow", dx: 4, dy: 4, blur: 3, color: black(128) }),
    fields: [{ key: "dx", label: "X" }, { key: "dy", label: "Y" }, { key: "blur", label: "Blur" }],
  },
  bevel: {
    label: "Inner bevel",
    start: () => ({ type: "bevel", width: 6, strength: 0.6, angle: 135 }),
    fields: [{ key: "width", label: "Width" }, percent("strength", "Strength"), ...direction],
  },
  outerBevel: {
    label: "Outer bevel",
    start: () => ({ type: "outerBevel", width: 6, strength: 0.75, angle: 135, color: [223, 0, 0, 255] }),
    fields: [{ key: "width", label: "Width" }, percent("strength", "Strength"), ...direction],
  },
  emboss: {
    label: "Emboss",
    start: () => ({ type: "emboss", width: 2, strength: 0.75, angle: 135, inset: false }),
    fields: [{ key: "width", label: "Depth" }, percent("strength", "Strength"), ...direction, { key: "inset", label: "Inset", check: true }],
  },
  solidShadow: {
    label: "Solid shadow",
    start: () => ({ type: "solidShadow", angle: -45, distance: 12, color: [128, 128, 128, 255] }),
    fields: [{ key: "angle", label: "Angle" }, { key: "distance", label: "Distance" }],
  },
  adjust: {
    label: "Brightness/contrast",
    start: () => ({ type: "adjust", brightness: 0, contrast: 0, saturation: 0 }),
    fields: [percent("brightness", "Bright"), percent("contrast", "Contrast"), percent("saturation", "Saturation")],
  },
  invert: { label: "Invert", start: () => ({ type: "invert" }), fields: [] },
  hueSaturation: {
    label: "Hue/saturation",
    start: () => ({ type: "hueSaturation", hue: 0, saturation: 0, lightness: 0, colorize: false }),
    fields: [
      { key: "hue", label: "Hue°" }, percent("saturation", "Saturation"), percent("lightness", "Lightness"),
      { key: "colorize", label: "Colorize", check: true },
    ],
  },
  levels: {
    label: "Levels",
    start: () => ({ type: "levels", rgb: tones(), red: tones(), green: tones(), blue: tones() }),
    fields: [],
  },
  autoLevels: { label: "Auto levels", start: () => ({ type: "autoLevels" }), fields: [] },
  curves: {
    label: "Curves",
    start: () => ({ type: "curves", rgb: straight(), red: straight(), green: straight(), blue: straight() }),
    fields: [],
  },
  colorFill: {
    label: "Color fill",
    start: () => ({ type: "colorFill", color: [255, 0, 0, 255], blend: "normal" }),
    fields: [],
  },
  convertToAlpha: { label: "Convert to alpha", start: () => ({ type: "convertToAlpha" }), fields: [] },
  findEdges: { label: "Find edges", start: () => ({ type: "findEdges" }), fields: [] },
  motionBlur: {
    label: "Motion blur",
    start: () => ({ type: "motionBlur", distance: 10, angle: 0 }),
    fields: [{ key: "distance", label: "Distance" }, { key: "angle", label: "Angle" }],
  },
  radialBlur: { label: "Radial blur", start: () => ({ type: "radialBlur", amount: 15 }), fields: [{ key: "amount", label: "Degrees" }] },
  zoomBlur: { label: "Zoom blur", start: () => ({ type: "zoomBlur", amount: 30 }), fields: [{ key: "amount", label: "Amount %" }] },
  sharpen: {
    label: "Sharpen",
    start: () => ({ type: "sharpen", amount: 0.5, radius: 1, threshold: 0 }),
    fields: [percent("amount", "Amount"), { key: "radius", label: "Radius" }, { key: "threshold", label: "Threshold" }],
  },
  outline: {
    label: "Stroke (layer style)",
    start: () => ({ type: "outline", width: 3, position: "outside", color: [0, 0, 0, 255] }),
    fields: [{ key: "width", label: "Width" }],
  },
  gradientOverlay: {
    label: "Gradient overlay",
    start: () => ({ type: "gradientOverlay", from: black(255), to: [255, 255, 255, 255], angle: 90, blend: "normal" }),
    fields: [{ key: "angle", label: "Angle" }],
  },
  patternOverlay: {
    label: "Pattern overlay",
    start: () => ({ type: "patternOverlay", texture: "canvas", amount: 0.5 }),
    fields: [percent("amount", "Amount")],
  },
  satin: {
    label: "Satin",
    start: () => ({ type: "satin", color: black(128), distance: 10, blur: 8, angle: 20 }),
    fields: [{ key: "distance", label: "Distance" }, { key: "blur", label: "Size" }, { key: "angle", label: "Angle" }],
  },
  noise: {
    label: "Add noise",
    start: () => ({ type: "noise", amount: 0.12, color: false }),
    fields: [percent("amount", "Amount"), { key: "color", label: "Color", check: true }],
  },
};
