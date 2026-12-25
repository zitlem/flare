// Which menu items an AI agent may choose. Every item in the menu bar is in one of these two
// lists; a test fails for one that is in neither.

export const AGENT_MENU: string[] = [
  "about", "new", "new-template",
  "undo", "redo", "copy-svg", "copy-css", "duplicate", "delete", "find", "spelling", "commands", "select-all", "deselect",
  "align-left", "align-center", "align-right", "align-top", "align-middle", "align-bottom", "distribute-across", "distribute-down",
  "image-size", "canvas-size", "canvas-right", "canvas-left", "page-grid", "sticker-sheet", "make-placeholder", "fit-picture", "fill-box", "fill-all", "empty-placeholder", "restore-boxes", "trim-canvas", "group", "ungroup", "space-auto", "space-across", "space-down", "union", "subtract", "intersect", "exclude", "make-mask",
  "add-hotspot", "add-slice", "make-symbol", "place-symbol", "make-button", "tween", "add-mask", "new-bitmap", "flatten-bitmap",
  "coloring-page", "trace", "join", "attach-text", "detach-text", "outline-stroke", "convert-to-path",
  "to-front", "forward", "backward", "to-back", "flip-horizontal", "flip-vertical", "rotate-right", "rotate-left",
  "add-page", "add-frame", "motion", "add-layer", "add-sublayer",
  "fullscreen", "help", "find-tool", "zoom-in", "zoom-out", "fit", "actual-size", "zoom-step", "pixel-preview", "rulers", "grid", "snap-grid", "snap",
  "clear-guides", "theme", "panels", "tool-keys", "language", "menu-keys", "next-tab", "previous-tab",
];

/** Items an agent may not choose, and why or what it uses instead. */
export const NOT_FOR_AGENTS: Record<string, string> = {
  open: "opens a system window; use the file tool",
  "open-recent": "reaches files outside the allowed folder; use the file tool",
  save: "may open a system window; use the file tool",
  "save-as": "opens a system window; use the file tool",
  print: "opens a system window",
  "recover-closed": "holds work the person closed without saving",
  "export-slices": "opens a system window; use the file tool, exportFolder slices",
  "export-table": "opens a system window; use the file tool, exportFolder table",
  "export-sprites": "opens a system window; use the file tool, exportFolder sprites",
  "export-html": "opens a system window; use the file tool, exportFolder html",
  "place-image": "opens a system window; use the file tool, place",
  "close-tab": "can discard work; use the file tool, close",
  quit: "can discard work",
  "check-updates": "can install software",
  "ai-control": "only the person may change what agents can do",
};
