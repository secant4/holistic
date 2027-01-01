import { describe, expect, it } from "vitest";
import type { Battery } from "../../lib/ipc";
import { charge, displayName, level, link, pick, status } from "./battery";

const b = (p: Partial<Battery>): Battery => ({ name: "x", model: "", kind: "mouse", connection: "usb", percent: null, charging: null, check: "skipped", ...p });

describe("Battery cards", () => {
  it("sorts levels, and never calls an unknown one empty", () => {
    expect([null, 0, 20, 21, 45, 46, 100].map(level)).toEqual(["unknown", "low", "low", "fair", "fair", "good", "good"]);
  });
  it("shows the right device per kind", () => {
    const list = [b({ name: "MX", percent: 80 }), b({ name: "Viper" }), b({ name: "Keys", kind: "keyboard" })];
    expect([pick(list, "mouse")?.name, pick(list, "keyboard")?.name, pick([], "mouse")]).toEqual(["MX", "Keys", undefined]);
  });
  it("says so when the charging state is not known", () => {
    expect([null, true, false].map((charging) => charge(b({ charging })))).toEqual(["Not reported", "Charging", "On battery"]);
  });

  it("names the Viper V3 Pro and the F75 HE, and says why their level is missing", () => {
    const razer = b({ name: "USB Input Device", model: "1532:00C1" });
    expect([displayName(razer), link(razer), status(razer).badge]).toEqual(["Razer Viper V3 Pro", "Wireless receiver", "Not exposed by Windows"]);
    expect(status(razer).text).toContain("Synapse");
    const aula = b({ model: "38A6:2729", kind: "keyboard", check: "absent" });
    expect([displayName(aula), status(aula).badge]).toEqual(["AULA F75 HE", "Not exposed by Windows or USB"]);
  });
  it("drops the explanation as soon as there is a level", () => {
    expect(status(b({ model: "38A6:2729", connection: "bluetooth", percent: 64 }))).toEqual({ badge: "Battery Telemetry", tone: "good", text: "From Windows" });
    expect(status(b({ percent: 64, check: "read" })).text).toBe("Read from the device");
    expect(status(b({ check: "silent" })).badge).toBe("No answer");
  });
});
