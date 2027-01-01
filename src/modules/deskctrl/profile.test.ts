import { describe, expect, it } from "vitest";
import { duplicateProfile, exportProfile, importProfile, newProfile, type Profile } from "./profile";

const full: Profile = {
  ...newProfile("Valorant"), executables: ["VALORANT-Win64-Shipping.exe"], dpiStages: [400, 800], activeDpi: 1,
  bindings: [{ input: "Mouse 4", action: "key", value: "Ctrl+Z" }], notes: "low sens",
};
const withField = (patch: object) => {
  const file = JSON.parse(exportProfile(full));
  return JSON.stringify({ ...file, profile: { ...file.profile, ...patch } });
};

describe("DeskCtrl profile files", () => {
  it("round-trips everything except the id", () => {
    const back = importProfile(exportProfile(full));
    expect({ ...back, id: full.id }).toEqual(full);
    expect(back.id).not.toBe(full.id);
  });

  it.each([
    ["executables", { executables: ["C:\\x\\game.exe"] }], ["executables", { executables: "a.exe" }],
    ["dpiStages", { dpiStages: [] }], ["dpiStages", { dpiStages: [10] }], ["activeDpi", { activeDpi: 2 }],
    ["pollingHz", { pollingHz: 999 }], ["bindings", { bindings: [{ input: "a", action: "run", value: "" }] }],
    ["lightingColor", { lightingColor: "red" }], ["name", { name: " " }], ["notes", { notes: null }],
  ])("rejects a bad %s", (field, patch) => {
    expect(() => importProfile(withField(patch))).toThrow(field);
  });

  it("rejects other files with a clear message", () => {
    expect(() => importProfile("{")).toThrow("not valid JSON");
    for (const t of ["null", "[]", '{"a":1}']) expect(() => importProfile(t)).toThrow("not a DeskCtrl profile");
    expect(() => importProfile('{"format":"holistic.deck-profile","version":9,"profile":{}}')).toThrow("version 9");
  });

  it("still reads files from before the new name", () => {
    const old = exportProfile(full).replace("holistic.desk-profile", "holistic.deck-profile");
    expect(importProfile(old).name).toBe("Valorant");
  });

  it("drops unknown binding fields", () => {
    const p = importProfile(withField({ bindings: [{ input: "a", action: "disabled", value: "", extra: 1 }] }));
    expect(p.bindings[0]).toEqual({ input: "a", action: "disabled", value: "" });
  });

  it("duplicates without stealing app bindings", () => {
    const d = duplicateProfile(full);
    expect(d).toMatchObject({ name: "Valorant copy", executables: [], dpiStages: [400, 800] });
    expect(d.id).not.toBe(full.id);
  });
});
