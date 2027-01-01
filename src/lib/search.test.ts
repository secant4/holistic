import { describe, expect, it } from "vitest";
import { score, split } from "./search";

describe("Search", () => {
  it("needs every word, and prefers the label over the description", () => {
    expect(score("eco blur", "Eco Mode", "Turns blur off")).toBeGreaterThan(0);
    expect(score("eco banana", "Eco Mode", "Turns blur off")).toBe(0);
    expect(score("vol", "Volume")).toBeGreaterThan(score("vol", "Sound volume"));
    expect(score("sound", "Sound volume")).toBeGreaterThan(score("sound", "Clicks", "A sound on buttons"));
    expect(score("thock", "Typing", "", "keyboard thock creamy")).toBeGreaterThan(0);
    expect(score("  ", "Volume")).toBe(0);
  });

  it("marks matches without losing text or tripping over symbols", () => {
    expect(split("Eco Mode", "mode")).toEqual([{ text: "Eco ", hit: false }, { text: "Mode", hit: true }]);
    for (const q of ["(", "a+b", "ffmpeg.exe", "ECO mo"]) expect(split("Eco (a+b) ffmpeg.exe", q).map((p) => p.text).join("")).toBe("Eco (a+b) ffmpeg.exe");
    expect(split("ffmpegXexe", "ffmpeg.exe").some((p) => p.hit)).toBe(false);
  });
});
