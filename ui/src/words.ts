// The names shown for the short words the engine uses.

import { t } from "./i18n.ts";

const NAMES: Record<string, string> = {
  normal: t("Normal"), multiply: t("Multiply"), screen: t("Screen"), overlay: t("Overlay"), darken: t("Darken"),
  lighten: t("Lighten"), colorDodge: t("Color Dodge"), colorBurn: t("Color Burn"), hardLight: t("Hard Light"),
  softLight: t("Soft Light"), difference: t("Difference"), exclusion: t("Exclusion"), hue: t("Hue"),
  saturation: t("Saturation"), color: t("Color"), luminosity: t("Luminosity"), average: t("Average"),
  additive: t("Additive"), subtractive: t("Subtractive"), negation: t("Negation"), invert: t("Invert"), erase: t("Erase"),
  solid: t("Solid"), dashed: t("Dashed"), dotted: t("Dotted"), round: t("Round"), butt: t("Butt"), square: t("Square"),
  miter: t("Miter"), bevel: t("Bevel"), none: t("None"),
  grain: t("Grain"), chalk: t("Chalk"), canvas: t("Canvas"), paper: t("Paper"), linen: t("Linen"), sand: t("Sand"),
  brick: t("Brick"), dots: t("Dots"), stripes: t("Stripes"), crosshatch: t("Crosshatch"), mesh: t("Mesh"), wood: t("Wood"),
  left: t("Left"), center: t("Center"), right: t("Right"), justify: t("Justify"), top: t("Top"), middle: t("Middle"),
  bottom: t("Bottom"), union: t("Union"), subtract: t("Subtract"), intersect: t("Intersect"), exclude: t("Exclude"),
  red: t("Red"), green: t("Green"), blue: t("Blue"), rgb: t("All channels"),
  path: t("Path"), rectangle: t("Rectangle"), ellipse: t("Ellipse"), polygon: t("Polygon"), star: t("Star"),
  text: t("Text"), picture: t("Picture"), bitmap: t("Bitmap"), group: t("Group"), combined: t("Combined"),
  instance: t("Instance"), layer: t("Layer"), "auto shape": t("Auto Shape"),
  placeholder: t("Placeholder"), "sticker sheet": t("Sticker sheet"),
};

/** The name of an engine word, or the word itself. */
export const word = (id: string) => NAMES[id] ?? id;
