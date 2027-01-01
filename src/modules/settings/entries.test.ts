import { describe, expect, it } from "vitest";
import { find, panels, type Entry } from "./entries";

const list: Entry[] = [
  { id: "theme", tab: "Appearance", group: "Appearance", label: "Theme", keywords: "oled dark" },
  { id: "volume", tab: "Sound", group: "Sound", label: "Volume" },
  { id: "typing", tab: "Sound", group: "In this window", label: "Keyboard", hint: "While you type", keywords: "creamy thock" },
  { id: "tray", tab: "General", group: "Tray", label: "Keep running in the tray", hint: "Sound carries on" },
  { id: "free", tab: "General", group: "Tray", label: "Free the window" },
];
const ids = (q: string) => find(list, q).map((e) => e.id);

describe("Settings search", () => {
  it("looks at labels, descriptions, keywords and sections", () => {
    expect(ids("theme")).toEqual(["theme"]);
    expect(ids("OLED")).toEqual(["theme"]);
    expect(ids("while type")).toEqual(["typing"]);
    expect(ids("general")).toEqual(["tray", "free"]);
    expect(ids("nothing here")).toEqual([]);
  });

  it("puts the better match first and keeps panels whole", () => {
    expect(ids("keyboard creamy")).toEqual(["typing"]);
    expect(ids("free tray")).toEqual(["free"]);
    const found = panels(find(list, "tray"));
    expect(found.map((p) => [p.key, p.items.map((e) => e.id)])).toEqual([["General/Tray", ["tray", "free"]]]);
  });

  it("keeps the order of sections when nothing is searched", () => {
    expect(panels(list).map((p) => p.group)).toEqual(["Appearance", "Sound", "In this window", "Tray"]);
  });
});
