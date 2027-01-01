import { describe, expect, it } from "vitest";
import { hue, monogram } from "./origin";

describe("Game identity", () => {
  it("shortens names to one or two letters", () => {
    const names = ["Wuthering Waves", "VALORANT", "Honkai: Star Rail", "The Finals", "Counter-Strike 2", "原神", "osu!", "Sea of Thieves", "!!!", ""];
    expect(names.map(monogram)).toEqual(["WW", "Va", "HS", "Fi", "CS", "原神", "Os", "ST", "?", "?"]);
  });
  it("gives a game one colour, however it is written", () => {
    expect(hue("Deadlock")).toBe(hue(" DEADLOCK "));
    const games = ["VALORANT", "Deadlock", "Terraria", "Roblox", "Fortnite", "Wuthering Waves", "Minecraft", "Apex Legends"];
    expect(new Set(games.map(hue)).size).toBeGreaterThan(4);
    expect(games.every((g) => hue(g) >= 0 && hue(g) < 360)).toBe(true);
  });
});
