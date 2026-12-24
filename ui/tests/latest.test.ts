import assert from "node:assert/strict";
import { test } from "node:test";
// @ts-expect-error a plain script
import { latest } from "../scripts/latest.mjs";

test("the update feed names each signed package and nothing unsigned", () => {
  const files = ["p/nsis/Flare_1.2.0_x64-setup.exe", "p/nsis/Flare_1.2.0_x64-setup.exe.sig", "p/deb/Flare.AppImage"];
  const feed = latest(files, "v1.2.0", () => "signed\n");
  assert.equal(feed.version, "1.2.0");
  assert.deepEqual(Object.keys(feed.platforms), ["windows-x86_64"]);
  assert.equal(feed.platforms["windows-x86_64"].signature, "signed");
  assert.ok(feed.platforms["windows-x86_64"].url.endsWith("/v1.2.0/Flare_1.2.0_x64-setup.exe"));
  assert.equal(latest(["p/x-setup.exe"], "v1.0.0", () => ""), null);
});
