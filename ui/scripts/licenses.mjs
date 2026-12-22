// Fails if a dependency that ships with Flare has a licence that has not been accepted.
// Flare's own licence is not chosen yet; this list allows permissive licences and MPL-2.0.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const ACCEPTED = new Set([
  "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0",
  "CC0-1.0", "ISC", "MIT", "MIT-0", "MPL-2.0", "Unicode-3.0", "Unlicense", "Zlib",
]);

/** True if the licence expression can be met with accepted licences only. */
function accepted(expression) {
  const words = expression.replaceAll("/", " OR ").match(/\(|\)|[^\s()]+(?: WITH [^\s()]+)?/g) ?? [];
  let at = 0;
  const either = () => {
    let ok = both();
    while (words[at] === "OR") {
      at++;
      ok = both() || ok;
    }
    return ok;
  };
  const both = () => {
    let ok = one();
    while (words[at] === "AND") {
      at++;
      ok = one() && ok;
    }
    return ok;
  };
  const one = () => {
    const word = words[at++];
    if (word !== "(") return ACCEPTED.has(word);
    const ok = either();
    at++;
    return ok;
  };
  return either();
}

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1"], { encoding: "utf8", maxBuffer: 1 << 28 }),
);
const found = metadata.packages.filter((p) => p.source).map((p) => [`${p.name} ${p.version}`, p.license]);

// What the interface bundles, not the tools that build it.
const lock = JSON.parse(readFileSync(new URL("../package-lock.json", import.meta.url), "utf8"));
for (const [path, info] of Object.entries(lock.packages)) {
  if (path && !info.dev) found.push([path.replace(/^.*node_modules\//, ""), info.license]);
}

const bad = found.filter(([, licence]) => !licence || !accepted(licence));
for (const [name, licence] of bad) console.error(`${name}: ${licence ?? "no licence given"}`);
console.log(`${found.length} dependencies checked, ${bad.length} not accepted`);
process.exit(bad.length ? 1 : 0);
