import assert from "node:assert/strict";
import { test } from "node:test";
import { mux } from "../src/mp4.ts";

/** The boxes at one level: each one's name and contents. */
function boxes(data: Uint8Array): Map<string, Uint8Array> {
  const out = new Map<string, Uint8Array>();
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  for (let at = 0; at < data.length; ) {
    const size = view.getUint32(at);
    assert.ok(size >= 8 && at + size <= data.length, "a box runs past its parent");
    out.set(String.fromCharCode(...data.subarray(at + 4, at + 8)), data.subarray(at + 8, at + size));
    at += size;
  }
  return out;
}

const word = (data: Uint8Array, at: number) => new DataView(data.buffer, data.byteOffset).getUint32(at * 4);

test("the boxes fit together and say where the pictures are and how long they show", () => {
  const samples = [
    { data: new Uint8Array([1, 2, 3]), duration: 200, key: true },
    { data: new Uint8Array([4, 5]), duration: 200, key: false },
    { data: new Uint8Array([6]), duration: 500, key: true },
  ];
  const file = mux(320, 240, new Uint8Array([1, 100, 0, 51]), samples);
  const top = boxes(file);
  assert.deepEqual([...top.keys()], ["ftyp", "mdat", "moov"]);
  const moov = boxes(top.get("moov")!);
  assert.equal(word(moov.get("mvhd")!, 4), 900);
  const trak = boxes(moov.get("trak")!);
  const minf = boxes(boxes(trak.get("mdia")!).get("minf")!);
  const stbl = boxes(minf.get("stbl")!);
  assert.deepEqual([1, 2, 3, 4, 5].map((i) => word(stbl.get("stts")!, i)), [2, 2, 200, 1, 500]);
  assert.deepEqual([1, 2, 3].map((i) => word(stbl.get("stss")!, i)), [2, 1, 3]);
  const offset = word(stbl.get("stco")!, 2);
  assert.deepEqual([...file.subarray(offset, offset + 6)], [1, 2, 3, 4, 5, 6]);
});
