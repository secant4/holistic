import { expect, test } from "vitest";
import { replayFit } from "./replay";

const base = { replaySeconds: 30, replayKbps: 10_000, replayMemoryMb: 48, desktopAudio: "default", mic: "" };

test("the defaults fit their own limit", () => {
  expect(replayFit(base)).toEqual({ needMb: 46, seconds: 30, fits: true });
});

test("a long or sharp buffer says how much the limit really holds", () => {
  const long = replayFit({ ...base, replaySeconds: 120 });
  expect(long.fits).toBe(false);
  expect(long.seconds).toBe(32);
  expect(long.needMb).toBeGreaterThan(150);
  expect(replayFit({ ...base, replaySeconds: 120, replayMemoryMb: long.needMb })).toMatchObject({ seconds: 120, fits: true });
  expect(replayFit({ ...base, replayKbps: 20_000 }).seconds).toBe(15);
});

test("every audio track counts", () => {
  expect(replayFit({ ...base, mic: "default" }).needMb).toBeGreaterThan(replayFit({ ...base, desktopAudio: "" }).needMb);
});
