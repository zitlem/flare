// The Auto Shapes and their settings, in the order of crates/model/src/autoshape.rs. A setting
// has a label and what to multiply it by to show it.

type Setting = [string, number];

export const AUTO_SHAPES: [string, string, Setting[]][] = [
  ["arrow", "Arrow", [["Head %", 100], ["Shaft %", 100]]],
  ["doubleArrow", "Double arrow", [["Head %", 100], ["Shaft %", 100]]],
  ["bentArrow", "Bent arrow", [["Shaft %", 100], ["Head %", 100]]],
  ["callout", "Callout", [["Body %", 100], ["Tail at %", 100]]],
  ["roundCallout", "Round callout", [["Body %", 100], ["Tail at %", 100]]],
  ["rounded", "Rounded rectangle", [["Corner %", 100]]],
  ["beveled", "Beveled rectangle", [["Corner %", 100]]],
  ["chamfer", "Chamfer rectangle", [["Corner %", 100]]],
  ["tab", "Tab", [["Slant %", 100], ["Corner %", 100]]],
  ["donut", "Doughnut", [["Hole %", 100]]],
  ["pie", "Pie", [["Start°", 360], ["End°", 360], ["Hole %", 100]]],
  ["lShape", "L-shape", [["Upright %", 100], ["Foot %", 100]]],
  ["smartPolygon", "Smart polygon", [["Sides", 1], ["Hole %", 100]]],
  ["spiral", "Spiral", [["Turns", 1], ["Inside %", 100]]],
  ["connector", "Connector line", [["Bend at %", 100]]],
  ["measure", "Measure line", [["Line at %", 100]]],
];
