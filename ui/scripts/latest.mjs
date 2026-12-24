// Writes the file installed copies read to find a newer Flare, from a release's signed
// packages. Writes nothing when there are no signatures.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const PLATFORMS = [
  ["windows-x86_64", /-setup\.exe$/],
  ["darwin-aarch64", /\.app\.tar\.gz$/],
  ["linux-x86_64", /\.AppImage$/],
];

export function latest(files, tag, signature) {
  const platforms = {};
  for (const [platform, kind] of PLATFORMS) {
    const file = files.find((f) => kind.test(f) && files.includes(`${f}.sig`));
    if (!file) continue;
    const name = file.split(/[/\\]/).pop();
    platforms[platform] = {
      signature: signature(`${file}.sig`).trim(),
      url: `https://github.com/zitlem/flare/releases/download/${tag}/${name}`,
    };
  }
  if (!Object.keys(platforms).length) return null;
  return { version: tag.replace(/^v/, ""), notes: `Flare ${tag.replace(/^v/, "")}`, pub_date: new Date().toISOString(), platforms };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [folder, tag, out] = process.argv.slice(2);
  const files = readdirSync(folder, { recursive: true }).map((f) => join(folder, f));
  const found = latest(files, tag, (f) => readFileSync(f, "utf8"));
  if (found) writeFileSync(out, JSON.stringify(found, null, 2));
  console.log(found ? `update feed for ${Object.keys(found.platforms).join(", ")}` : "no signed packages");
}
