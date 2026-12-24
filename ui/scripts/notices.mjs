// Writes the licence texts of everything that ships with Flare to the file named, for a release.
// Run `npm ci` first, so the interface's packages are there.

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const out = process.argv[2];
if (!out) throw new Error("usage: node scripts/notices.mjs <file>");

/** Each distinct licence text, with the dependencies it came with. */
const texts = new Map();
const without = [];

function add(name, licence, folder) {
  const files = existsSync(folder)
    ? readdirSync(folder).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f)).sort()
    : [];
  let found = false;
  for (const file of files) {
    const path = join(folder, file);
    if (!statSync(path).isFile()) continue;
    const text = readFileSync(path, "utf8").replaceAll("\r\n", "\n").trim();
    if (!texts.has(text)) texts.set(text, new Set());
    texts.get(text).add(`${name} (${licence})`);
    found = true;
  }
  if (!found) without.push(`${name} (${licence})`);
}

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1", "--all-features"], { encoding: "utf8", maxBuffer: 1 << 28 }),
);
for (const p of metadata.packages) {
  if (p.source) add(`${p.name} ${p.version}`, p.license, dirname(p.manifest_path));
}

const ui = fileURLToPath(new URL("..", import.meta.url));
const lock = JSON.parse(readFileSync(join(ui, "package-lock.json"), "utf8"));
for (const [path, info] of Object.entries(lock.packages)) {
  if (path && !info.dev) add(`${path.replace(/^.*node_modules\//, "")} ${info.version}`, info.license, join(ui, path));
}

const rule = "=".repeat(72);
let notices = "Third-party software in Flare\nFlare itself is AGPL-3.0-or-later. It includes the libraries below, under their own licences.\n";
for (const [text, names] of texts) {
  notices += `\n${rule}\n${[...names].sort().join(", ")}\n${"-".repeat(72)}\n${text}\n`;
}
if (without.length) notices += `\n${rule}\nPublished without a licence file, under the licence named:\n${without.sort().join("\n")}\n`;
writeFileSync(out, notices);
console.log(`${texts.size} licence texts, ${without.length} dependencies without a file`);
