import cargo from "../../src-tauri/Cargo.toml?raw";
import tauri from "../../src-tauri/tauri.conf.json";
import { version } from "../../package.json";
import { expect, it } from "vitest";

it("has one version number, in package.json", () => {
  expect(tauri.version).toBe("../package.json");
  // Cargo cannot read it from there, so a release has to change both.
  expect(cargo.match(/^version = "(.+)"$/m)?.[1]).toBe(version);
});
