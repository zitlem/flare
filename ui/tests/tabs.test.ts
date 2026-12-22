import assert from "node:assert/strict";
import { test } from "node:test";
import { add, close, turn, type Tabs } from "../src/tabs.ts";

const three = [1, 2, 3].reduce<Tabs<{ id: number }>>((t, id) => add(t, { id }), { items: [], active: null });

test("a new tab comes to the front", () => assert.equal(three.active, 3));

test("closing the front tab picks a neighbour", () => {
  assert.equal(close({ ...three, active: 2 }, 2).active, 3);
  assert.equal(close(three, 3).active, 2);
  assert.equal(close(three, 1).active, 3);
  assert.equal(close(close(close(three, 1), 2), 3).active, null);
});

test("turning wraps around", () => {
  assert.equal(turn(three, 1).active, 1);
  assert.equal(turn(three, -1).active, 2);
});
