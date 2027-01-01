import { describe, expect, it } from "vitest";
import type { AppId, Settings } from "../../lib/ipc";
import { arrange, move, toggle } from "./tiles";

const all: AppId[] = ["snapback", "editor", "capture", "deskctrl", "froobies", "settings"];
const home = (h: Partial<Settings["home"]> = {}): Settings["home"] => ({ order: [], pinned: [], hidden: [], compact: false, tourSeen: false, ...h });
const order = (h: Settings["home"]) => { const { pinned, rest } = arrange(h, all); return [...pinned, ...rest]; };

describe("Start screen", () => {
  it("shows everything at first, and pinned tiles before the rest", () => {
    expect(order(home())).toEqual(all);
    expect(order(home({ pinned: ["froobies", "capture"] }))).toEqual(["capture", "froobies", "snapback", "editor", "deskctrl", "settings"]);
  });

  it("ignores unknown, repeated and switched-off tiles", () => {
    expect(order(home({ order: ["nope", "editor", "editor"] }))).toEqual(["editor", "snapback", "capture", "deskctrl", "froobies", "settings"]);
    expect(arrange(home({ order: ["editor"], pinned: ["editor"] }), ["snapback", "settings"]).pinned).toEqual([]);
  });

  it("never hides Settings", () => {
    const { rest, hidden } = arrange(home({ hidden: [...all] }), all);
    expect(rest).toEqual(["settings"]);
    expect(hidden).toHaveLength(5);
  });

  it("moves tiles within their group and stops at the ends", () => {
    const h = home({ pinned: ["editor", "capture"] });
    expect(order(move(h, all, "capture", -1)).slice(0, 2)).toEqual(["capture", "editor"]);
    expect(move(h, all, "editor", -1)).toBe(h);
    expect(order(move(h, all, "snapback", 1))).toEqual(["editor", "capture", "deskctrl", "snapback", "froobies", "settings"]);
    expect(move(home({ order: ["froobies"] }), ["snapback", "editor", "settings"], "snapback", 1).order).toContain("froobies");
  });

  it("toggles membership", () => {
    expect(toggle(toggle([], "a"), "a")).toEqual([]);
  });
});
