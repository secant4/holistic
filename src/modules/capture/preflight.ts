import type { PreflightCheck } from "../../lib/ipc";

/** Only these stop every recording. An unplugged mic or a full drive is reported, and refused on start. */
const ESSENTIAL = ["ffmpeg", "encoder"];

export const canRecord = (checks: PreflightCheck[]) => !checks.some((c) => c.status === "fail" && ESSENTIAL.includes(c.id));

/** One line for the button: the worst result, and how many share it. */
export function overall(checks: PreflightCheck[]): { status: PreflightCheck["status"]; text: string } {
  const count = (s: PreflightCheck["status"]) => checks.filter((c) => c.status === s).length;
  const [fail, warn] = [count("fail"), count("warn")];
  if (fail) return { status: "fail", text: `${fail} ${fail === 1 ? "problem" : "problems"}` };
  if (warn) return { status: "warn", text: `${warn} ${warn === 1 ? "warning" : "warnings"}` };
  return { status: "ok", text: "All checks passed" };
}
