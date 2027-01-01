// Release build with installer. Rust writes the paths of its source files into the program, and those contain the
// name of whoever builds it, so they are replaced first. Use this, not a plain `tauri build`, for anything you share.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");
const cargo = process.env.CARGO_HOME ?? path.join(os.homedir(), ".cargo");
// Later rules win, so the more exact ones come last.
const flags = [[os.homedir(), "home"], [cargo, "cargo"], [root, "holistic"]].map(([from, to]) => `--remap-path-prefix=${from}=${to}`);
const env = { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") };

// Running copies only accept updates signed with Holistic's key. Without it, in a fork for example, the build makes a
// plain installer. The variables are the ones Tauri knows, so a build server can set them itself.
const key = path.join(os.homedir(), ".tauri", "holistic.key");
if (!env.TAURI_SIGNING_PRIVATE_KEY && fs.existsSync(key)) env.TAURI_SIGNING_PRIVATE_KEY = key;
const signs = !!env.TAURI_SIGNING_PRIVATE_KEY;
env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ??= "";
const unsigned = signs ? [] : ["--config", JSON.stringify({ bundle: { createUpdaterArtifacts: false } })];
const tauri = path.join(root, "node_modules/@tauri-apps/cli/tauri.js");
const run = spawnSync(process.execPath, [tauri, "build", ...unsigned, ...process.argv.slice(2)], { cwd: root, env, stdio: "inherit" });
if (run.status !== 0) process.exit(run.status ?? 1);

const program = fs.readFileSync(path.join(root, "src-tauri/target/release/Holistic.exe"));
for (const secret of [os.homedir(), root]) {
  if (program.includes(secret) || program.includes(Buffer.from(secret, "utf16le"))) {
    console.error(`The program still contains ${secret}. Do not share it.`);
    process.exit(1);
  }
}
console.log("No personal paths in the program.");
console.log(signs ? "Signed for updates. For a release, go on with: npm run app:latest -- notes.txt" : "Without the signing key: this installer works, but cannot be offered as an update.");
