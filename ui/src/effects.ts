// The live effects: what a new one starts as and which settings the panel shows.

import { t } from "./i18n.ts";
import type { Color, Effect } from "./types";

export type Field =
  | { key: string; label: string; scale?: number }
  | { key: string; label: string; check: true };

export type Tones = { low: number; high: number; gamma: number; outLow: number; outHigh: number };

const tones = (): Tones => ({ low: 0, high: 255, gamma: 1, outLow: 0, outHigh: 255 });
const straight = (): [number, number][] => [[0, 0], [255, 255]];
const black = (alpha: number): Color => [0, 0, 0, alpha];

type Kind = { label: string; start: () => Effect; fields: Field[] };

const direction: Field[] = [{ key: "angle", label: t("Light angle") }];
const percent = (key: string, label: string): Field => ({ key, label: `${label} %`, scale: 100 });

export const EFFECTS: Record<Effect["type"], Kind> = {
  shadow: {
    label: t("Drop shadow"),
    start: () => ({ type: "shadow", dx: 6, dy: 6, blur: 4, color: black(128), spread: 0 }),
    fields: [{ key: "dx", label: "X" }, { key: "dy", label: "Y" }, { key: "blur", label: t("Blur") }, { key: "spread", label: t("Spread") }],
  },
  glow: {
    label: t("Glow"),
    start: () => ({ type: "glow", blur: 8, color: [255, 200, 40, 255], spread: 0 }),
    fields: [{ key: "blur", label: t("Blur") }, { key: "spread", label: t("Spread") }],
  },
  blur: { label: t("Gaussian blur"), start: () => ({ type: "blur", radius: 4 }), fields: [{ key: "radius", label: t("Radius") }] },
  innerShadow: {
    label: t("Inner shadow"),
    start: () => ({ type: "innerShadow", dx: 4, dy: 4, blur: 3, color: black(128) }),
    fields: [{ key: "dx", label: "X" }, { key: "dy", label: "Y" }, { key: "blur", label: t("Blur") }],
  },
  bevel: {
    label: t("Inner bevel"),
    start: () => ({ type: "bevel", width: 6, strength: 0.6, angle: 135 }),
    fields: [{ key: "width", label: t("Width") }, percent("strength", t("Strength")), ...direction],
  },
  outerBevel: {
    label: t("Outer bevel"),
    start: () => ({ type: "outerBevel", width: 6, strength: 0.75, angle: 135, color: [223, 0, 0, 255] }),
    fields: [{ key: "width", label: t("Width") }, percent("strength", t("Strength")), ...direction],
  },
  emboss: {
    label: t("Emboss"),
    start: () => ({ type: "emboss", width: 2, strength: 0.75, angle: 135, inset: false }),
    fields: [{ key: "width", label: t("Depth") }, percent("strength", t("Strength")), ...direction, { key: "inset", label: t("Inset"), check: true }],
  },
  solidShadow: {
    label: t("Solid shadow"),
    start: () => ({ type: "solidShadow", angle: -45, distance: 12, color: [128, 128, 128, 255] }),
    fields: [{ key: "angle", label: t("Angle") }, { key: "distance", label: t("Distance") }],
  },
  adjust: {
    label: t("Brightness/contrast"),
    start: () => ({ type: "adjust", brightness: 0, contrast: 0, saturation: 0 }),
    fields: [percent("brightness", t("Bright")), percent("contrast", t("Contrast")), percent("saturation", t("Saturation"))],
  },
  invert: { label: t("Invert"), start: () => ({ type: "invert" }), fields: [] },
  hueSaturation: {
    label: t("Hue/saturation"),
    start: () => ({ type: "hueSaturation", hue: 0, saturation: 0, lightness: 0, colorize: false }),
    fields: [
      { key: "hue", label: t("Hue°") }, percent("saturation", t("Saturation")), percent("lightness", t("Lightness")),
      { key: "colorize", label: t("Colorize"), check: true },
    ],
  },
  levels: {
    label: t("Levels"),
    start: () => ({ type: "levels", rgb: tones(), red: tones(), green: tones(), blue: tones() }),
    fields: [],
  },
  autoLevels: { label: t("Auto levels"), start: () => ({ type: "autoLevels" }), fields: [] },
  curves: {
    label: t("Curves"),
    start: () => ({ type: "curves", rgb: straight(), red: straight(), green: straight(), blue: straight() }),
    fields: [],
  },
  colorFill: {
    label: t("Color fill"),
    start: () => ({ type: "colorFill", color: [255, 0, 0, 255], blend: "normal" }),
    fields: [],
  },
  convertToAlpha: { label: t("Convert to alpha"), start: () => ({ type: "convertToAlpha" }), fields: [] },
  findEdges: { label: t("Find edges"), start: () => ({ type: "findEdges" }), fields: [] },
  motionBlur: {
    label: t("Motion blur"),
    start: () => ({ type: "motionBlur", distance: 10, angle: 0 }),
    fields: [{ key: "distance", label: t("Distance") }, { key: "angle", label: t("Angle") }],
  },
  radialBlur: { label: t("Radial blur"), start: () => ({ type: "radialBlur", amount: 15 }), fields: [{ key: "amount", label: t("Degrees") }] },
  zoomBlur: { label: t("Zoom blur"), start: () => ({ type: "zoomBlur", amount: 30 }), fields: [{ key: "amount", label: t("Amount %") }] },
  sharpen: {
    label: t("Sharpen"),
    start: () => ({ type: "sharpen", amount: 0.5, radius: 1, threshold: 0 }),
    fields: [percent("amount", t("Amount")), { key: "radius", label: t("Radius") }, { key: "threshold", label: t("Threshold") }],
  },
  outline: {
    label: t("Stroke (layer style)"),
    start: () => ({ type: "outline", width: 3, position: "outside", color: [0, 0, 0, 255] }),
    fields: [{ key: "width", label: t("Width") }],
  },
  gradientOverlay: {
    label: t("Gradient overlay"),
    start: () => ({ type: "gradientOverlay", from: black(255), to: [255, 255, 255, 255], angle: 90, blend: "normal" }),
    fields: [{ key: "angle", label: t("Angle") }],
  },
  patternOverlay: {
    label: t("Pattern overlay"),
    start: () => ({ type: "patternOverlay", texture: "canvas", amount: 0.5 }),
    fields: [percent("amount", t("Amount"))],
  },
  satin: {
    label: t("Satin"),
    start: () => ({ type: "satin", color: black(128), distance: 10, blur: 8, angle: 20 }),
    fields: [{ key: "distance", label: t("Distance") }, { key: "blur", label: t("Size") }, { key: "angle", label: t("Angle") }],
  },
  noise: {
    label: t("Add noise"),
    start: () => ({ type: "noise", amount: 0.12, color: false }),
    fields: [percent("amount", t("Amount")), { key: "color", label: t("Color"), check: true }],
  },
};
