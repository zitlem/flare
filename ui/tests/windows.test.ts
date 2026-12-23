import { test } from "node:test";
import assert from "node:assert/strict";
import { defaultFamily } from "../src/fonts.ts";
import { pcKeys } from "../src/i18n.ts";
import { onPc, pressed } from "../src/keys.ts";

test("Mac key names are written as PC ones", () => {
  assert.equal(pcKeys("Undo (⌘Z)"), "Undo (Ctrl+Z)");
  assert.equal(pcKeys("Redo (⇧⌘Z)"), "Redo (Ctrl+Shift+Z)");
  assert.equal(pcKeys("Zoom (Option: out)"), "Zoom (Alt: out)");
});

const press = (code: string, key: string, held: { shiftKey?: boolean; altKey?: boolean; ctrlKey?: boolean } = {}) =>
  pressed({ code, key, ctrlKey: true, altKey: false, shiftKey: false, metaKey: false, ...held });

test("a key press is matched to the menu's way of writing it", () => {
  assert.equal(press("KeyZ", "z"), onPc("Ctrl+Z"));
  assert.equal(press("KeyZ", "Z", { shiftKey: true }), onPc("CmdOrCtrl+Shift+Z"));
  assert.equal(press("Equal", "="), onPc("Ctrl+="));
  assert.equal(press("Digit1", "1", { altKey: true }), onPc("Ctrl+Alt+1"));
  assert.equal(press("ArrowUp", "ArrowUp", { shiftKey: true }), onPc("Ctrl+Shift+Up"));
  // A Russian layout types a Cyrillic letter; the key's place counts.
  assert.equal(press("KeyZ", "я"), onPc("Ctrl+Z"));
  assert.equal(press("ControlLeft", "Control"), null);
  assert.equal(press("KeyZ", "z", { ctrlKey: false }), null);
});

test("new text uses a font the computer has", () => {
  assert.equal(defaultFamily(["Arial", "Helvetica Neue"]), "Helvetica Neue");
  assert.equal(defaultFamily(["Adobe Arabic", "Arial", "Segoe UI"]), "Arial");
  assert.equal(defaultFamily(["DejaVu Sans"]), "DejaVu Sans");
});
