import type { Diagnostics } from "../../lib/ipc";

const ENCODERS = [
  { value: "h264_amf", label: "AMD AMF H.264" },
  { value: "hevc_amf", label: "AMD AMF HEVC" },
  { value: "h264_nvenc", label: "NVIDIA NVENC H.264" },
  { value: "hevc_nvenc", label: "NVIDIA NVENC HEVC" },
  { value: "libx264", label: "x264 (CPU)" },
];

/** Names for what is in use, which can also be Windows' own encoder. That one is only a last resort and cannot be picked. */
export const encoderName = (id: string) => (id === "h264_mf" ? "Media Foundation H.264" : ENCODERS.find((e) => e.value === id)?.label ?? id);

/** For an issue report: what is used, and whether Holistic picked it. */
export const encoderFact = (chosen: string, used: string, auto: string) => (chosen === "auto" ? [auto || used, "(automatic)"].filter(Boolean).join(" ") : used || chosen);

/** What can be picked on this PC. Until the test is done, and for a choice that stopped working, nothing is hidden. */
export function encoderOptions(chosen: string, diag?: Pick<Diagnostics, "ffmpeg" | "autoEncoder">) {
  const fails = (id: string) => diag?.ffmpeg?.encoders.find((e) => e.id === id)?.works === false;
  const auto = diag?.ffmpeg?.encoders.find((e) => e.id === diag.autoEncoder)?.label;
  return [
    { value: "auto", label: auto ? `Automatic: ${auto}` : "Automatic" },
    ...ENCODERS.filter((e) => e.value === chosen || !fails(e.value)).map((e) => ({ ...e, label: e.label + (fails(e.value) ? " (not working here)" : "") })),
  ];
}
