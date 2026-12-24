// Starting pages for cards, posters and the like: SVG made of shapes, gradients and text, so
// everything stays editable and nothing has to be downloaded first.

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
  ["thanks", t("Thank you card")],
  ["certificate", t("Certificate")],
];

/** Colour sets each template comes in: background, a second background, two accents, ink. */
export const PALETTES: [string, string, string, string, string][] = [
  ["#fff6f0", "#ffd9e4", "#ff5c8a", "#ffb02e", "#4a2545"],
  ["#eef8ff", "#c9e4ff", "#2f6fed", "#19b5a5", "#14274e"],
  ["#f6f4ea", "#dfe8cf", "#3f7d4e", "#d9822b", "#27382b"],
  ["#1e1b3a", "#3b2f6b", "#ff7ab6", "#ffd166", "#ffffff"],
];

/** The page's size; a certificate lies on its side. */
export function sizeOf(kind: string, paper: string): [number, number] {
  const [w, h] = PAPERS[paper] ?? PAPERS.letter;
  return kind === "certificate" ? [h, w] : [w, h];
}

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const n = (value: number) => Math.round(value * 10) / 10;

export function template(kind: string, paper: string, palette = 0): string {
  const [w, h] = sizeOf(kind, paper);
  const [ground, soft, first, second, ink] = PALETTES[palette] ?? PALETTES[0];
  const x = (f: number) => n(w * f);
  const y = (f: number) => n(h * f);
  /** Scales with the page's shorter side. */
  const u = (size: number) => n((Math.min(w, h) / 1275) * size);

  const text = (words: string, at: number, size: number, color: string, weight = 400, font = "Arial", across = 0.5) => {
    // Long words, as some languages have, are set smaller to stay on the page.
    const fitted = Math.min(u(size), Math.floor((w * 0.8) / Math.max(1, words.length * 0.56)));
    return `<text x="${x(across)}" y="${y(at)}" font-family="${font}" font-size="${fitted}" font-weight="${weight}" text-anchor="middle" fill="${color}">${escape(words)}</text>`;
  };
  const rect = (left: number, top: number, width: number, height: number, fill: string, round = 0, more = "") =>
    `<rect x="${n(left)}" y="${n(top)}" width="${n(width)}" height="${n(height)}" rx="${n(round)}" fill="${fill}" ${more}/>`;
  const dot = (cx: number, cy: number, r: number, fill: string, more = "") =>
    `<circle cx="${n(cx)}" cy="${n(cy)}" r="${n(r)}" fill="${fill}" ${more}/>`;
  const path = (d: string, fill: string, more = "") => `<path d="${d}" fill="${fill}" ${more}/>`;
  const line = (d: string, color: string, width: number, more = "") =>
    `<path d="${d}" fill="none" stroke="${color}" stroke-width="${n(width)}" stroke-linecap="round" ${more}/>`;
  const background = (top: string, bottom: string) =>
    `<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${top}"/><stop offset="1" stop-color="${bottom}"/></linearGradient></defs>${rect(0, 0, w, h, "url(#g)")}`;
  const heart = (cx: number, cy: number, s: number, fill: string, more = "") =>
    path(
      `M${n(cx)} ${n(cy + s * 0.9)}C${n(cx - s * 1.6)} ${n(cy - s * 0.1)} ${n(cx - s * 0.8)} ${n(cy - s * 1.2)} ${n(cx)} ${n(cy - s * 0.45)}C${n(cx + s * 0.8)} ${n(cy - s * 1.2)} ${n(cx + s * 1.6)} ${n(cy - s * 0.1)} ${n(cx)} ${n(cy + s * 0.9)}Z`,
      fill, more);
  const star = (cx: number, cy: number, r: number, fill: string) =>
    path(
      `M${Array.from({ length: 10 }, (_, i) => {
        const a = (i * Math.PI) / 5 - Math.PI / 2;
        const far = i % 2 ? r * 0.45 : r;
        return `${n(cx + Math.cos(a) * far)} ${n(cy + Math.sin(a) * far)}`;
      }).join("L")}Z`,
      fill);
  /** Scattered pieces, placed the same way each time, keeping the middle clear. */
  const confetti = (count: number, colors: string[]) =>
    Array.from({ length: count }, (_, i) => {
      const across = (i * 0.618034) % 1;
      const down = (i * 0.414214) % 1;
      if (across > 0.08 && across < 0.92 && down > 0.1 && down < 0.9) return "";
      const color = colors[i % colors.length];
      return i % 3 === 0
        ? rect(x(across), y(down), u(26), u(11), color, u(4), `transform="rotate(${(i * 47) % 180} ${x(across)} ${y(down)})"`)
        : dot(x(across), y(down), u(7 + (i % 4) * 3), color);
    }).join("");
  const balloon = (cx: number, cy: number, r: number, fill: string) =>
    line(`M${n(cx)} ${n(cy + r * 1.3)}Q${n(cx - r * 0.5)} ${n(cy + r * 2.2)} ${n(cx + r * 0.1)} ${n(cy + r * 3.2)}`, ink, u(3), 'opacity="0.5"') +
    `<ellipse cx="${n(cx)}" cy="${n(cy)}" rx="${n(r)}" ry="${n(r * 1.22)}" fill="${fill}"/>` +
    path(`M${n(cx)} ${n(cy + r * 1.18)}l${n(-r * 0.14)} ${n(r * 0.2)}h${n(r * 0.28)}Z`, fill) +
    `<ellipse cx="${n(cx - r * 0.35)}" cy="${n(cy - r * 0.45)}" rx="${n(r * 0.18)}" ry="${n(r * 0.3)}" fill="#ffffff" opacity="0.45"/>`;

  const pages: Record<string, () => string[]> = {
    birthday: () => {
      const flags = Array.from({ length: 11 }, (_, i) => {
        const left = x(i / 11);
        const top = y(0.035) + Math.sin((i / 10) * Math.PI) * u(45);
        return path(`M${n(left + u(10))} ${n(top)}h${n(w / 11 - u(20))}L${n(left + w / 22)} ${n(top + u(105))}Z`, [first, second, soft][i % 3]);
      }).join("");
      const layer = (top: number, width: number, height: number, fill: string) => rect((w - w * width) / 2, y(top), w * width, h * height, fill, u(22));
      const drips = Array.from({ length: 7 }, (_, i) => dot(x(0.285) + i * x(0.0715), y(0.658), u(26), "#ffffff")).join("");
      const candles = [0.4, 0.5, 0.6]
        .map((at) => rect(x(at) - u(9), y(0.515), u(18), y(0.065), second, u(8)) + heart(x(at), y(0.502), u(19), first))
        .join("");
      return [
        background(ground, soft),
        confetti(130, [first, second, ink]),
        line(`M0 ${y(0.035)}Q${x(0.5)} ${n(y(0.035) + u(90))} ${w} ${y(0.035)}`, ink, u(4)),
        flags,
        text(t("Happy Birthday!"), 0.225, 132, first, 700),
        balloon(x(0.2), y(0.36), u(78), first),
        balloon(x(0.32), y(0.41), u(60), second),
        balloon(x(0.8), y(0.36), u(78), second),
        balloon(x(0.68), y(0.41), u(60), first),
        candles,
        layer(0.58, 0.4, 0.07, first),
        layer(0.65, 0.52, 0.09, second),
        layer(0.64, 0.52, 0.02, "#ffffff"),
        drips,
        rect(x(0.18), y(0.74), x(0.64), u(22), ink, u(11), 'opacity="0.25"'),
        text(t("Wishing you a wonderful day"), 0.84, 56, ink, 400, "Georgia"),
      ];
    },
    invitation: () => {
      const sprig = (cx: number, cy: number, turn: number) =>
        `<g transform="translate(${n(cx)} ${n(cy)}) rotate(${turn})">` +
        line(`M0 0Q${u(120)} ${u(10)} ${u(260)} ${u(-6)}M0 0Q${u(10)} ${u(120)} ${u(-6)} ${u(260)}`, second, u(6)) +
        [70, 140, 210].map((d) =>
          `<ellipse cx="${u(d)}" cy="${u(22)}" rx="${u(30)}" ry="${u(13)}" fill="${second}" opacity="0.7" transform="rotate(32 ${u(d)} ${u(22)})"/>` +
          `<ellipse cx="${u(22)}" cy="${u(d)}" rx="${u(13)}" ry="${u(30)}" fill="${second}" opacity="0.7" transform="rotate(-32 ${u(22)} ${u(d)})"/>`).join("") +
        Array.from({ length: 6 }, (_, i) => dot(Math.cos(i) * u(30), Math.sin(i) * u(30), u(30), first, 'opacity="0.85"')).join("") +
        dot(0, 0, u(22), soft) +
        "</g>";
      const rule = (at: number) =>
        line(`M${x(0.3)} ${y(at)}H${x(0.45)}M${x(0.55)} ${y(at)}H${x(0.7)}`, first, u(4)) + star(x(0.5), y(at), u(22), first);
      return [
        background(ground, soft),
        rect(u(60), u(60), w - u(120), h - u(120), "none", u(12), `stroke="${ink}" stroke-width="${u(3)}"`),
        rect(u(80), u(80), w - u(160), h - u(160), "none", u(8), `stroke="${first}" stroke-width="${u(8)}"`),
        sprig(u(120), u(120), 0),
        sprig(w - u(120), h - u(120), 180),
        text(t("You are invited"), 0.3, 118, ink, 700, "Georgia"),
        rule(0.37),
        text(t("Join us for a celebration"), 0.46, 56, ink, 400, "Georgia"),
        rect(x(0.2), y(0.53), x(0.6), y(0.2), "#ffffff", u(30), 'opacity="0.75"'),
        text(t("Date and time"), 0.61, 52, "#333333", 700, "Georgia"),
        text(t("Place"), 0.68, 52, "#333333", 400, "Georgia"),
        rule(0.78),
        text(t("Please tell us if you can come"), 0.84, 40, ink, 400, "Georgia"),
      ];
    },
    poster: () => {
      const hill = (top: number, lift: number, fill: string, more = "") =>
        path(`M0 ${y(top)}C${x(0.25)} ${y(top - lift)} ${x(0.45)} ${y(top + lift)} ${x(0.7)} ${y(top)}S${x(0.92)} ${y(top - lift)} ${w} ${y(top - lift / 2)}V${h}H0Z`, fill, more);
      return [
        background(ink === "#ffffff" ? ground : first, ink === "#ffffff" ? first : soft),
        dot(x(0.5), y(0.53), u(330), second, 'opacity="0.25"'),
        dot(x(0.5), y(0.53), u(250), second, 'opacity="0.45"'),
        dot(x(0.5), y(0.53), u(180), second),
        hill(0.62, 0.07, first, 'opacity="0.7"'),
        hill(0.7, -0.05, ink === "#ffffff" ? soft : second, 'opacity="0.9"'),
        hill(0.78, 0.06, ink === "#ffffff" ? "#120f26" : ink),
        text(t("Big Title"), 0.2, 200, "#ffffff", 700),
        rect(x(0.4), y(0.23), x(0.2), u(14), second, u(7)),
        text(t("A few words about it"), 0.3, 62, "#ffffff"),
        text(t("Date and time"), 0.88, 58, "#ffffff", 700),
        text(t("Place"), 0.93, 44, "#ffffff"),
      ];
    },
    flyer: () => {
      const row = (at: number, words: string, color: string) =>
        rect(x(0.12), y(at) - u(62), x(0.76), u(96), "#ffffff", u(48)) +
        dot(x(0.12) + u(48), y(at) - u(14), u(30), color) +
        text(words, at, 44, "#222222", 700, "Arial", 0.52);
      return [
        rect(0, 0, w, h, ink === "#ffffff" ? ground : soft),
        path(`M0 0H${w}V${y(0.3)}L0 ${y(0.4)}Z`, first),
        path(`M0 ${y(0.4)}L${w} ${y(0.3)}V${y(0.325)}L0 ${y(0.425)}Z`, second),
        dot(x(0.9), y(0.05), u(170), "#ffffff", 'opacity="0.12"'),
        dot(x(0.06), y(0.3), u(110), "#ffffff", 'opacity="0.12"'),
        text(t("Headline"), 0.17, 190, "#ffffff", 700),
        text(t("What is happening"), 0.25, 62, "#ffffff"),
        row(0.52, t("When: date and time"), first),
        row(0.6, t("Where: address"), second),
        row(0.68, t("Free entry"), first),
        star(x(0.14), y(0.78), u(46), second),
        star(x(0.86), y(0.78), u(46), second),
        text(t("Everyone is welcome"), 0.79, 58, ink === "#ffffff" ? "#ffffff" : ink, 700),
        rect(0, y(0.88), w, h - y(0.88), first),
        text(t("For more information"), 0.95, 40, "#ffffff"),
      ];
    },
    thanks: () => [
      background(ground, soft),
      confetti(90, [first, second]),
      heart(x(0.5), y(0.34), u(230), first),
      heart(x(0.3), y(0.22), u(62), second, 'opacity="0.9"'),
      heart(x(0.72), y(0.46), u(86), second, 'opacity="0.9"'),
      `<ellipse cx="${x(0.44)}" cy="${y(0.29)}" rx="${u(40)}" ry="${u(70)}" fill="#ffffff" opacity="0.3" transform="rotate(35 ${x(0.44)} ${y(0.29)})"/>`,
      text(t("Thank you!"), 0.66, 180, ink, 700, "Georgia"),
      rect(x(0.38), y(0.7), x(0.24), u(10), first, u(5)),
      text(t("Your kindness means a lot"), 0.78, 54, ink, 400, "Georgia"),
      text(t("With love"), 0.88, 44, ink, 400, "Georgia"),
    ],
    certificate: () => {
      const corner = (cx: number, cy: number) => dot(cx, cy, u(46), first) + star(cx, cy, u(28), "#ffffff");
      const ribbon = (tilt: number) =>
        path(`M${x(0.5) - u(30)} ${y(0.8)}l${u(tilt - 30)} ${u(150)}l${u(36)} ${u(-30)}l${u(36)} ${u(30)}l${u(-tilt)} ${u(-150)}Z`, first);
      return [
        rect(0, 0, w, h, ink === "#ffffff" ? ground : "#fffdf6"),
        rect(u(40), u(40), w - u(80), h - u(80), "none", u(10), `stroke="${first}" stroke-width="${u(26)}"`),
        rect(u(82), u(82), w - u(164), h - u(164), "none", u(4), `stroke="${second}" stroke-width="${u(6)}"`),
        corner(u(82), u(82)),
        corner(w - u(82), u(82)),
        corner(u(82), h - u(82)),
        corner(w - u(82), h - u(82)),
        text(t("Certificate"), 0.23, 130, ink, 700, "Georgia"),
        text(t("This is awarded to"), 0.34, 44, ink, 400, "Georgia"),
        text(t("Name"), 0.48, 100, first, 700, "Georgia"),
        line(`M${x(0.25)} ${y(0.52)}H${x(0.75)}`, second, u(5)),
        text(t("for a job well done"), 0.61, 46, ink, 400, "Georgia"),
        ribbon(-10),
        ribbon(60),
        dot(x(0.5), y(0.76), u(100), second),
        dot(x(0.5), y(0.76), u(74), "none", `stroke="#ffffff" stroke-width="${u(6)}"`),
        star(x(0.5), y(0.76), u(48), "#ffffff"),
        line(`M${x(0.13)} ${y(0.82)}H${x(0.34)}M${x(0.66)} ${y(0.82)}H${x(0.87)}`, ink, u(3)),
        text(t("Date"), 0.87, 34, ink, 400, "Georgia", 0.235),
        text(t("Signature"), 0.87, 34, ink, 400, "Georgia", 0.765),
      ];
    },
  };
  const body = (pages[kind] ?? pages.birthday)().join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${body}</svg>`;
}
