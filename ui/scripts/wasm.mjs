// Builds the core for the interface. A script rather than a shell line, so that it runs the
// same on macOS, Windows and Linux.

import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
const run = (program, args) => execFileSync(program, args, { cwd: root, stdio: "inherit" });

run("cargo", ["build", "--release", "-p", "flare-wasm", "--target", "wasm32-unknown-unknown"]);
run(fileURLToPath(new URL("../../.tools/bin/wasm-bindgen", import.meta.url)), [
  "--target", "web", "--out-dir", "ui/src/pkg", "target/wasm32-unknown-unknown/release/flare_wasm.wasm",
]);
