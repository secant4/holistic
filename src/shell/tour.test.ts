import { describe, expect, it } from "vitest";
import { place, stepsFor } from "./tour";

const all = { snapback: true, editor: true, capture: true, deskctrl: true, froobies: true };
const card = { w: 340, h: 220 };
const view = { w: 1320, h: 840 };

describe("Guided tour", () => {
  it("covers Home, Eco Mode, clips, Discord and DeskCtrl in order", () => {
    expect(stepsFor(all).map((s) => s.view)).toEqual(["home", "home", "snapback", "editor", "editor", "deskctrl", "deskctrl", "home"]);
  });
  it("skips modules that are off, but always starts and ends at Home", () => {
    expect(stepsFor({ ...all, editor: false, deskctrl: false }).map((s) => s.view)).toEqual(["home", "home", "snapback", "home"]);
  });
  it("puts the card next to its target", () => {
    expect(place({ x: 600, y: 60, w: 100, h: 40 }, card, view)).toEqual({ x: 480, y: 116 });
    expect(place({ x: 600, y: 700, w: 100, h: 100 }, card, view)).toEqual({ x: 480, y: 464 });
    expect(place({ x: 20, y: 30, w: 200, h: 780 }, card, view)).toEqual({ x: 236, y: 310 });
    expect(place({ x: 900, y: 30, w: 400, h: 780 }, card, view)).toEqual({ x: 544, y: 310 });
  });
  it("never leaves the window", () => {
    expect(place({ x: 1250, y: 10, w: 60, h: 30 }, card, view).x).toBe(1320 - 340 - 12);
    expect(place({ x: 0, y: 0, w: 1320, h: 840 }, card, view)).toEqual(place(null, card, view));
  });
});
