import { describe, expect, it } from "vitest";
import type { PreflightCheck } from "../../lib/ipc";
import { canRecord, overall } from "./preflight";

const c = (id: string, status: PreflightCheck["status"]): PreflightCheck => ({ id, status, label: id, detail: "" });

describe("pre-flight", () => {
  it("blocks recording only for FFmpeg and encoder failures", () => {
    expect(canRecord([c("ffmpeg", "fail")])).toBe(false);
    expect(canRecord([c("ffmpeg", "ok"), c("encoder", "fail")])).toBe(false);
    expect(canRecord([c("ffmpeg", "ok"), c("encoder", "warn"), c("mic", "fail")])).toBe(true);
  });
  it("summarises by the worst result", () => {
    expect(overall([c("a", "ok")])).toEqual({ status: "ok", text: "All checks passed" });
    expect(overall([c("a", "warn"), c("b", "ok")])).toEqual({ status: "warn", text: "1 warning" });
    expect(overall([c("a", "warn"), c("b", "fail"), c("d", "fail")])).toEqual({ status: "fail", text: "2 problems" });
  });
});
