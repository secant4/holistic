import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { describe, expect, it } from "vitest";
import conf from "../src-tauri/tauri.conf.json";
import { checkSignature, manifest } from "./latest.mjs";

/** A throwaway key and signature, built like `tauri signer` does it. */
function signer(id = "12345678") {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url");
  const text = (...l) => Buffer.from(`${l.join("\n")}\n`).toString("base64");
  return {
    pubkey: text("untrusted comment: key", Buffer.concat([Buffer.from(`Ed${id}`), raw]).toString("base64")),
    make: (file, comment = "timestamp:1\tfile:a.exe\tversion:1.2.3") => {
      const s = sign(null, createHash("blake2b512").update(file).digest(), privateKey);
      return text("untrusted comment: signature", Buffer.concat([Buffer.from(`ED${id}`), s]).toString("base64"), `trusted comment: ${comment}`, sign(null, Buffer.concat([s, Buffer.from(comment)]), privateKey).toString("base64"));
    },
  };
}
const file = Buffer.from("an installer");

describe("release files", () => {
  it("accept only the right key, file and version note", () => {
    const a = signer(), other = signer("87654321");
    expect(checkSignature(file, a.make(file), a.pubkey)).toBe("1.2.3");
    expect(checkSignature(file, a.make(file, "timestamp:1"), a.pubkey)).toBe("");
    expect(() => checkSignature(file, other.make(file), a.pubkey)).toThrow("another key");
    expect(() => checkSignature(file, signer().make(file), a.pubkey)).toThrow("does not belong");
    expect(() => checkSignature(Buffer.from("changed"), a.make(file), a.pubkey)).toThrow("does not belong");
    const forged = Buffer.from(Buffer.from(a.make(file), "base64").toString().replace("1.2.3", "9.9.9")).toString("base64");
    expect(() => checkSignature(file, forged, a.pubkey)).toThrow("was changed");
  });
  it("point at the installer of exactly this version", () => {
    const m = manifest({ version: "1.2.3", notes: "Faster", date: new Date(0), signature: " abc\n", repo: "https://github.com/secant4/holistic" });
    expect(m).toEqual({ version: "1.2.3", notes: "Faster", pub_date: "1970-01-01T00:00:00.000Z", platforms: { "windows-x86_64": { signature: "abc", url: "https://github.com/secant4/holistic/releases/download/v1.2.3/Holistic_1.2.3_x64-setup.exe" } } });
  });
});

it("only takes signed updates from Holistic's own page", () => {
  const u = conf.plugins.updater;
  expect(u.endpoints).toEqual(["https://github.com/secant4/holistic/releases/latest/download/latest.json"]);
  expect(u.requireSignedVersion).toBe(true);
  expect(Object.keys(u).filter((k) => /dangerous|downgrade/i.test(k))).toEqual([]);
  expect(Buffer.from(u.pubkey, "base64").toString()).toMatch(/^untrusted comment: minisign public key: [0-9A-F]{16}\n\S{56}\n?$/);
});
