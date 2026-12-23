// The Auto Shapes and their settings, in the order of crates/model/src/autoshape.rs. A setting
// has a label and what to multiply it by to show it.

import { t } from "./i18n.ts";
type Setting = [string, number];

export const AUTO_SHAPES: [string, string, Setting[]][] = [
  ["arrow", t("Arrow"), [[t("Head %"), 100], [t("Shaft %"), 100]]],
  ["doubleArrow", t("Double arrow"), [[t("Head %"), 100], [t("Shaft %"), 100]]],
  ["bentArrow", t("Bent arrow"), [[t("Shaft %"), 100], [t("Head %"), 100]]],
  ["callout", t("Callout"), [[t("Body %"), 100], [t("Tail at %"), 100]]],
  ["roundCallout", t("Round callout"), [[t("Body %"), 100], [t("Tail at %"), 100]]],
  ["rounded", t("Rounded rectangle"), [[t("Corner %"), 100]]],
  ["beveled", t("Beveled rectangle"), [[t("Corner %"), 100]]],
  ["chamfer", t("Chamfer rectangle"), [[t("Corner %"), 100]]],
  ["tab", t("Tab"), [[t("Slant %"), 100], [t("Corner %"), 100]]],
  ["donut", t("Doughnut"), [[t("Hole %"), 100]]],
  ["pie", t("Pie"), [[t("Start°"), 360], [t("End°"), 360], [t("Hole %"), 100]]],
  ["lShape", t("L-shape"), [[t("Upright %"), 100], [t("Foot %"), 100]]],
  ["smartPolygon", t("Smart polygon"), [[t("Sides"), 1], [t("Hole %"), 100]]],
  ["spiral", t("Spiral"), [[t("Turns"), 1], [t("Inside %"), 100]]],
  ["connector", t("Connector line"), [[t("Bend at %"), 100]]],
  ["measure", t("Measure line"), [[t("Line at %"), 100]]],
];
