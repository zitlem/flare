import assert from "node:assert/strict";
import { test } from "node:test";
import { corrected } from "../src/find.ts";

test("a correction replaces just the word, counting as JavaScript does", () => {
  assert.equal(corrected("😀 teh cat", { start: 3, length: 3 }, "the"), "😀 the cat");
});
