import { describe, expect, it } from "vitest";
import type { SoundProfile } from "../lib/ipc";
import { clickSound, keySound } from "./synth";

const RATE = 44_100;
const PROFILES: SoundProfile[] = ["pom", "tactile", "muted"];
const rms = (s: Float32Array) => Math.sqrt(s.reduce((n, v) => n + v * v, 0) / s.length);

/** Where the middle of the energy lies, in Hz. */
function centre(s: Float32Array): number {
  let [sum, weighted] = [0, 0];
  for (let f = 40; f < 9000; f += 40) {
    let [re, im] = [0, 0];
    for (let i = 0; i < s.length; i++) {
      re += s[i]! * Math.cos((2 * Math.PI * f * i) / RATE);
      im += s[i]! * Math.sin((2 * Math.PI * f * i) / RATE);
    }
    const power = re * re + im * im;
    sum += power;
    weighted += power * f;
  }
  return weighted / sum;
}

describe("Synthesised sounds", () => {
  it("are short, clean at both ends and never too loud", () => {
    for (const s of [...PROFILES.map((p) => keySound(p, 0, RATE)), clickSound(0, RATE)]) {
      expect(s.length / RATE).toBeLessThan(0.15);
      expect(Math.max(...s.map(Math.abs))).toBeLessThanOrEqual(0.901);
      expect(Math.abs(s[0]!)).toBeLessThan(0.01);
      expect(Math.abs(s.at(-1)!)).toBeLessThan(0.001);
      expect(s.every(Number.isFinite)).toBe(true);
    }
  });

  it("keep the keyboard low and round, and the muted one quietest", () => {
    for (const p of PROFILES) expect(centre(keySound(p, 1, RATE)), p).toBeLessThan(900);
    expect(centre(keySound("pom", 1, RATE))).toBeLessThan(centre(keySound("tactile", 1, RATE)));
    expect(rms(keySound("muted", 1, RATE))).toBeLessThan(rms(keySound("pom", 1, RATE)) / 2);
  });

  it("vary between keys but stay the same for one key", () => {
    expect(keySound("pom", 2, RATE)).toEqual(keySound("pom", 2, RATE));
    expect(keySound("pom", 2, RATE)).not.toEqual(keySound("pom", 3, RATE));
  });
});
