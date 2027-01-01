import { describe as group, expect, it } from "vitest";
import type { Battery, DeskPart, Setup } from "../../lib/ipc";
import { asText, badges, changed, changesFor, charge, describe, level, link, merge, pick, reason, sleepOptions, verdict } from "./battery";
import { newProfile } from "./profile";

const b = (p: Partial<Battery> = {}): Battery => ({
  name: "Mouse", model: "", kind: "mouse", connection: "usb", percent: null, charging: null, check: "skipped", detail: "", link: "", note: "",
  support: "unsupported", talks: false, probe: false, setup: null, app: null, last: null, ...p,
});
const razer = (p: Partial<Battery> = {}) => b({ name: "Razer Viper V3 Pro", model: "1532:00C1", link: "Wireless USB receiver", talks: true, support: "partial", ...p });
const synapse = (running: boolean) => ({ id: "synapse", name: "Razer Synapse", running });
const setup = (p: Partial<Setup> = {}): Setup => ({
  can: { battery: "read", dpi: "write", polling: "write", sleep: "write", profile: "none" }, dpi: 1600, dpiSteps: [{ min: 100, max: 35000, step: 50 }],
  pollingHz: 1000, pollingOptions: [125, 500, 1000, 2000], sleepSeconds: 300, sleepRange: [60, 900], profile: null, profiles: 0, note: "", ...p,
});
const texts = (x: Battery, retrying = false, rgb = false) => badges(x, retrying, rgb).map((y) => y.text);

group("battery levels", () => {
  it("are grouped for the color and never shown for nothing", () => {
    expect([null, 5, 20, 21, 45, 46].map(level)).toEqual(["unknown", "low", "low", "fair", "fair", "good"]);
  });
  it("prefer the device that has one", () => {
    const list = [b({ name: "A", percent: 50 }), b({ name: "B" }), b({ name: "K", kind: "keyboard" })];
    expect([pick(list, "mouse")?.name, pick(list, "keyboard")?.name, pick([], "mouse")]).toEqual(["A", "K", undefined]);
  });
  it("say how the device is connected and powered", () => {
    expect([link(razer()), link(b({ connection: "bluetooth" })), link(b())]).toEqual(["Wireless USB receiver", "Bluetooth", "USB or wireless receiver"]);
    expect([null, true, false].map((charging) => charge(b({ charging })))).toEqual(["Charging state not reported", "Charging", "On battery"]);
  });
  it("keep what a device said when only Windows is asked again", () => {
    const old = { ...b({ name: "Viper", check: "absent" }), at: 1 };
    const now = (d: Battery) => merge([old], { readMs: 9, canAsk: true, openRgb: false, paused: null, devices: [d] })[0]!;
    expect(now(b({ name: "Viper", app: synapse(true) }))).toEqual({ ...old, app: synapse(true) });
    expect(now(b({ name: "Viper", percent: 50 }))).toMatchObject({ percent: 50, at: 9 });
    expect(now(b({ name: "Other" }))).toMatchObject({ check: "skipped", at: 9 });
  });
});

group("badges", () => {
  it("name the source of a level", () => {
    expect(texts(razer({ percent: 45, check: "read" }))).toEqual(["Direct HID (No OEM App)", "Partial", "Standalone HID"]);
    expect(texts(b({ percent: 80, connection: "bluetooth" }))).toEqual(["Windows/BLE"]);
    expect(texts(razer({ last: { percent: 45, ms: 1 } }))).toEqual(["Not exposed by Windows", "Last Known", "Partial", "Standalone HID"]);
  });
  it("tell a sleeping mouse from one without a level", () => {
    const asleep = razer({ check: "asleep", last: { percent: 45, ms: 1 }, app: synapse(false) });
    expect(texts(asleep, true)).toEqual(["Asleep / Retrying", "Last Known", "Partial", "OEM App Installed"]);
    expect(texts(asleep)[0]).toBe("Asleep");
  });
  it("show the other programs for a device", () => {
    expect(texts(b(), false, true)).toEqual(["Not exposed by Windows", "Unsupported", "OpenRGB Available"]);
    expect(badges(razer({ app: synapse(true) }), false, false).at(-1)!.title).toContain("and running");
  });
});

group("reasons", () => {
  it("always say something, and never that Holistic is broken", () => {
    for (const check of ["skipped", "absent", "silent", "asleep", "inUse", "locked"] as const) for (const asked of [false, true]) {
      expect(reason(b({ check, detail: check === "locked" ? "Vendor-locked report." : "" }), asked, null).length).toBeGreaterThan(15);
    }
  });
  it("name what stands in the way", () => {
    expect(reason(razer(), true, "while Deep Rock Galactic is running")).toBe("The HID check is paused while Deep Rock Galactic is running.");
    expect(reason(razer({ app: synapse(true) }), true, null)).toContain("Read again to ask anyway");
    expect(reason(razer({ app: synapse(true), check: "inUse" }), true, null)).toContain("probably Razer Synapse");
    expect(reason(razer(), false, null)).toContain("can ask the device itself");
    expect(reason(b({ note: "AULA keeps it.", check: "absent" }), true, null)).toContain("AULA keeps it.");
  });
});

group("settings on a device", () => {
  it("only send what would change and is allowed", () => {
    const s = setup({ can: { ...setup().can, sleep: "read" } });
    expect(changed([{ what: "dpi", value: 1600 }, { what: "polling", value: 500 }, { what: "sleep", value: 60 }, { what: "profile", value: 1 }], s)).toEqual([{ what: "polling", value: 500 }]);
  });
  it("take from a profile what the device offers", () => {
    const p = { ...newProfile(), dpiStages: [800, 1625], pollingHz: 8000 };
    expect(changesFor(p, setup())).toEqual([{ what: "dpi", value: 800 }]);
    expect(changesFor({ ...p, activeDpi: 1, pollingHz: 2000 }, setup())).toEqual([{ what: "polling", value: 2000 }]);
  });
  it("are spelled out before they are made", () => {
    expect(describe({ what: "sleep", value: 60 }, setup())).toEqual({ name: "Sleeps after", from: "5 minutes", to: "1 minute" });
    expect(describe({ what: "profile", value: 0 }, setup({ profile: 2 }))).toEqual({ name: "Profile", from: "3", to: "1" });
    expect(describe({ what: "dpi", value: 800 }, setup({ dpi: null })).from).toBe("unknown");
  });
  it("offer the time a device is set to, even an odd one", () => {
    expect(sleepOptions(setup({ sleepSeconds: 400, sleepRange: [60, 600] })).map((o) => o.label)).toEqual(["1 minute", "2 minutes", "3 minutes", "5 minutes", "400 seconds", "10 minutes"]);
  });
});

it("describes the parts of a keyboard for an issue", () => {
  const sizes = { input: 0, output: 4097, feature: 65, battery: false, private: { bytes: 64, answer: "empty" }, content: "" } as const;
  const parts: DeskPart[] = [{ name: "MI_00", usagePage: 1, usage: 6, sizes: null }, { name: "MI_03", usagePage: 0xff67, usage: 0x61, sizes }];
  expect(asText(parts)).toContain("MI_00 | 0001:0006 | - | - | - | Keyboard or mouse input, not opened\nMI_03 | FF67:0061 | 0 | 4097 | 65 | Maker's own report, 64 bytes, all 0");
  expect(verdict(parts)).toContain("no byte to map");
  expect(verdict([])).toContain("not connected");
  expect(verdict([{ ...parts[1]!, sizes: { ...sizes, private: { bytes: 64, answer: "unknown" }, content: "01 40" } }])).toContain("which byte is the level");
});
