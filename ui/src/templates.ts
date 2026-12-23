// Starting pages for cards, posters and the like: SVG text, so everything stays editable.

import { fitted } from "./clipart.ts";
import { t } from "./i18n.ts";

/** Paper in pixels at 150 to an inch. */
export const PAPERS: Record<string, [width: number, height: number]> = {
  letter: [1275, 1650],
  a4: [1240, 1754],
};
export const PPI = 150;

export const TEMPLATES: [id: string, name: string][] = [
  ["birthday", t("Birthday card")],
  ["invitation", t("Invitation")],
  ["poster", t("Poster")],
  ["flyer", t("Flyer")],
];

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** The clipart each template is decorated with, by file name. */
export const DECOR: Record<string, string[]> = {
  birthday: ["party-balloons", "birthday-cake", "gift-boxes", "flower_wreath"],
  invitation: ["castle"],
  poster: ["sunny_cloud", "oak_tree", "cottage"],
  flyer: ["butterfly", "tulips"],
};

export function template(kind: string, paper: string, pieces: Record<string, string> = {}): string {
  const [w, h] = PAPERS[paper] ?? PAPERS.letter;
  const text = (words: string, y: number, size: number, color: string, weight = 400) =>
    `<text x="${w / 2}" y="${Math.round(h * y)}" font-family="Arial" font-size="${size}" font-weight="${weight}" text-anchor="middle" fill="${color}">${escape(words)}</text>`;
  const art = (id: string, x: number, y: number, width: number, height: number) =>
    fitted(pieces[id] ?? "", w * x, h * y, w * width, h * height);
  const page = (color: string) => `<rect x="0" y="0" width="${w}" height="${h}" fill="${color}"/>`;
  const frame = (color: string) =>
    `<rect x="45" y="45" width="${w - 90}" height="${h - 90}" rx="40" fill="none" stroke="${color}" stroke-width="14"/>`;

  const pages: Record<string, () => string[]> = {
    birthday: () => [
      page("#fff3f8"),
      frame("#ff8fbd"),
      text(t("Happy Birthday!"), 0.17, 116, "#d81b60", 700),
      art("party-balloons", 0.08, 0.22, 0.34, 0.3),
      art("gift-boxes", 0.62, 0.3, 0.3, 0.24),
      art("birthday-cake", 0.2, 0.44, 0.6, 0.3),
      text(t("Wishing you a wonderful day"), 0.78, 54, "#6a3d6a"),
      art("flower_wreath", 0.4, 0.82, 0.2, 0.12),
    ],
    invitation: () => [
      page("#f4f0ff"),
      frame("#b57bff"),
      text(t("You are invited"), 0.15, 104, "#5e35b1", 700),
      art("castle", 0.2, 0.2, 0.6, 0.38),
      text(t("Date and time"), 0.68, 56, "#333333"),
      text(t("Place"), 0.74, 56, "#333333"),
      text(t("Please tell us if you can come"), 0.84, 44, "#5e35b1"),
    ],
    poster: () => [
      page("#8fd0ff"),
      art("sunny_cloud", 0.66, 0.03, 0.3, 0.18),
      `<rect x="0" y="${h * 0.68}" width="${w}" height="${h * 0.32}" fill="#7cc653"/>`,
      text(t("Big Title"), 0.28, 150, "#1a3d6d", 700),
      art("oak_tree", 0.04, 0.42, 0.34, 0.32),
      art("cottage", 0.45, 0.44, 0.5, 0.3),
      text(t("A few words about it"), 0.84, 58, "#ffffff", 700),
    ],
    flyer: () => [
      page("#ffffff"),
      `<rect x="0" y="0" width="${w}" height="${h * 0.2}" fill="#ff6b57"/>`,
      text(t("Headline"), 0.13, 124, "#ffffff", 700),
      art("butterfly", 0.3, 0.24, 0.4, 0.2),
      text(t("What is happening"), 0.53, 70, "#222222", 700),
      text(t("When: date and time"), 0.63, 48, "#333333"),
      text(t("Where: address"), 0.68, 48, "#333333"),
      art("tulips", 0.06, 0.76, 0.18, 0.18),
      art("tulips", 0.76, 0.76, 0.18, 0.18),
      text(t("Everyone is welcome"), 0.87, 46, "#d81b60", 700),
    ],
  };
  const body = (pages[kind] ?? pages.birthday)().join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${body}</svg>`;
}
