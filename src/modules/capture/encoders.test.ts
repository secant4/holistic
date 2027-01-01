import { expect, test } from "vitest";
import type { Diagnostics } from "../../lib/ipc";
import { encoderFact, encoderName, encoderOptions } from "./encoders";

const pc = (...works: string[]) => {
  const encoders = ["h264_amf", "hevc_amf", "h264_nvenc", "hevc_nvenc", "libx264"].map((id) => ({ id, label: id.toUpperCase(), works: works.includes(id), problem: null }));
  return { autoEncoder: works[0] ?? null, ffmpeg: { encoders } } as unknown as Diagnostics;
};
const values = (chosen: string, diag?: Diagnostics) => encoderOptions(chosen, diag).map((o) => o.value);

test("only what works on this PC can be picked", () => {
  const nvidia = pc("h264_nvenc", "hevc_nvenc", "libx264");
  expect(values("auto", nvidia)).toEqual(["auto", "h264_nvenc", "hevc_nvenc", "libx264"]);
  expect(encoderOptions("auto", nvidia)[0]!.label).toBe("Automatic: H264_NVENC");
  expect(values("auto", pc("h264_amf", "libx264"))).toEqual(["auto", "h264_amf", "libx264"]);
});

test("a choice that stopped working stays visible", () => {
  expect(encoderOptions("hevc_amf", pc("libx264")).find((o) => o.value === "hevc_amf")!.label).toContain("not working here");
  expect(values("auto")).toHaveLength(6);
  expect(encoderOptions("auto")[0]!.label).toBe("Automatic");
});

test("encoders have readable names", () => {
  expect(["h264_nvenc", "h264_mf", "new_one"].map(encoderName)).toEqual(["NVIDIA NVENC H.264", "Media Foundation H.264", "new_one"]);
});

test("a report says what is used, also when Holistic picked it", () => {
  expect(encoderFact("auto", "", "h264_nvenc")).toBe("h264_nvenc (automatic)");
  expect(encoderFact("auto", "", "")).toBe("(automatic)");
  expect(encoderFact("hevc_nvenc", "libx264", "libx264")).toBe("libx264");
  expect(encoderFact("hevc_nvenc", "", "h264_nvenc")).toBe("hevc_nvenc");
});
