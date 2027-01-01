// Writes what a GitHub release needs besides the installer: `latest.json`, which running copies of Holistic ask for, and
// `SHA256SUMS.txt`. Run it after `npm run app:build`:
//   npm run app:latest -- notes.txt
// The notes are shown in Holistic as plain text, so keep them short and without Markdown.
import { createHash, createPublicKey, verify } from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const lines = (base64) => Buffer.from(base64.trim(), "base64").toString("utf8").split(/\r?\n/);
const ed25519 = (raw) => createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: raw.toString("base64url") }, format: "jwk" });

/** Checks a minisign signature the way Holistic will. Throws what is wrong, returns the version it was made for. */
export function checkSignature(file, signature, pubkey) {
  const key = Buffer.from(lines(pubkey)[1], "base64");
  const [, main, trusted, global] = lines(signature);
  const made = Buffer.from(main, "base64");
  const comment = trusted.replace(/^trusted comment: /, "");
  if (!made.subarray(2, 10).equals(key.subarray(2, 10))) throw new Error("The installer was signed with another key than the one in tauri.conf.json.");
  const open = ed25519(key.subarray(10));
  const digest = made.subarray(0, 2).toString() === "ED" ? createHash("blake2b512").update(file).digest() : file;
  if (!verify(null, digest, open, made.subarray(10))) throw new Error("The signature does not belong to this installer. Build again.");
  if (!verify(null, Buffer.concat([made.subarray(10), Buffer.from(comment)]), open, Buffer.from(global, "base64"))) throw new Error("The signature file was changed.");
  return comment.match(/(?:^|\t)version:([^\t]+)/)?.[1] ?? "";
}

export const manifest = ({ version, notes, date, signature, repo }) => ({
  version, notes, pub_date: date.toISOString(),
  platforms: { "windows-x86_64": { signature: signature.trim(), url: `${repo}/releases/download/v${version}/Holistic_${version}_x64-setup.exe` } },
});

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  try {
    const root = path.resolve(import.meta.dirname, "..");
    const read = (f) => fs.readFileSync(path.join(root, f), "utf8");
    const { version } = JSON.parse(read("package.json"));
    const { pubkey, endpoints } = JSON.parse(read("src-tauri/tauri.conf.json")).plugins.updater;
    const dir = path.join(root, "src-tauri/target/release/bundle/nsis"), name = `Holistic_${version}_x64-setup.exe`;
    for (const f of [name, `${name}.sig`]) if (!fs.existsSync(path.join(dir, f))) throw new Error(`${f} is missing. Run npm run app:build with the signing key in ~/.tauri/holistic.key.`);
    const installer = fs.readFileSync(path.join(dir, name)), signature = fs.readFileSync(path.join(dir, `${name}.sig`), "utf8");
    const signed = checkSignature(installer, signature, pubkey);
    if (signed !== version) throw new Error(`The installer was signed for version ${signed || "unknown"}, not ${version}.`);
    const notes = process.argv[2] ? fs.readFileSync(process.argv[2], "utf8").trim() : "";
    const repo = endpoints[0].split("/releases/")[0];
    fs.writeFileSync(path.join(dir, "latest.json"), `${JSON.stringify(manifest({ version, notes, date: new Date(), signature, repo }), null, 2)}\n`);
    fs.writeFileSync(path.join(dir, "SHA256SUMS.txt"), `${createHash("sha256").update(installer).digest("hex")} *${name}\n`);
    console.log(`Signature is good. Wrote latest.json and SHA256SUMS.txt for ${version}${notes ? "" : ", without notes"}.\nThe release needs all three files from ${path.relative(root, dir)}:\n  ${name}\n  latest.json\n  SHA256SUMS.txt`);
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
