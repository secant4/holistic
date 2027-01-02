import { describe, expect, it } from "vitest";
import form from "../../.github/ISSUE_TEMPLATE/crash_report.yml?raw";
import { crashFacts, crashReport, explain, headline } from "./crash";
import type { CrashCause, Incident } from "./ipc";
import { issueLink, LINK_LIMIT } from "./report";

const AT = Date.UTC(2027, 0, 1, 20);
const CAPTURE = "Replay buffer: h264_amf, VsrcAmf, full size, 60 fps, 30000 kbps";
const PC: Incident["pc"] = {
  cpu: "AMD Ryzen 7 7800X3D 8-Core Processor", ramGb: 32,
  gpus: [{ name: "AMD Radeon RX 9070 XT", vramGb: 16, driver: "32.0.32031.5009", adrenalin: "26.12.1", date: "12-13-2026" }],
  antivirus: ["Norton 360"], vpn: ["Norton VPN TAP-Adapter"],
};
const incident = (cause: CrashCause, p: Partial<Incident> = {}): Incident => ({
  at: AT, back: null, cause, version: "0.3.0", running: [], resets: [], hardware: 0, os: "Windows 11 (26200)", pc: PC,
  steps: [{ at: AT - 200_000, text: "Start: 0.3.0" }, { at: AT - 5000, text: CAPTURE }, { at: AT, text: "FFmpeg ended by itself: code 0xc0000005, AcquireNextFrame failed" }], ...p,
});
const blue = (code: number, ...params: string[]): CrashCause => ({ kind: "blueScreen", code, params });
const all = (i: Incident) => { const e = explain(i); return [e.what, ...e.text, ...e.advice].join("\n"); };

describe("the explanation", () => {
  it("names the graphics driver for its stop codes, and what Holistic had to do with it", () => {
    const i = incident(blue(0x116), { back: AT + 60_000, running: [CAPTURE] });
    expect(explain(i)).toMatchObject({ title: "Your PC crashed", what: "Blue screen 0x116 VIDEO_TDR_FAILURE" });
    expect(all(i)).toMatch(/graphics driver stopped working[\s\S]*cannot crash Windows by itself[\s\S]*from AMD[\s\S]*x264/);
    expect(all(i)).not.toContain("Norton");
    const idle = all(incident(blue(0x116)));
    expect(idle).toContain("little to do with this");
    expect(idle).not.toContain("x264");
  });
  it("says so where the code is not known, or Holistic may not have been running", () => {
    expect(headline(incident(blue(0xabc)))).toBe("Blue screen 0xABC");
    expect(all(incident(blue(0x116), { version: "" }))).toContain("not known");
  });
  it("does not invent a reason for a power cut", () => {
    const text = all(incident({ kind: "powerLoss", button: false }, { running: [CAPTURE] }));
    expect(text).toMatch(/could not write down a reason[\s\S]*EXPO[\s\S]*power cables/);
    expect(text).not.toContain("graphics driver stopped");
  });
  it("brings up Norton where its drivers or its guard can be the reason", () => {
    expect(all(incident(blue(0xd1)))).toContain("Norton 360 and Norton VPN TAP-Adapter bring drivers of their own");
    expect(all(incident({ kind: "closed" }))).toMatch(/or Norton 360\.[\s\S]*quarantine of Norton 360/);
    const defender = { ...PC, antivirus: ["Microsoft Defender Antivirus"], vpn: [] };
    expect(all(incident({ kind: "closed" }, { pc: defender }))).toMatch(/an antivirus program\.[\s\S]*Windows Security/);
    expect(all(incident(blue(0xd1), { pc: defender }))).not.toContain("of its own. Update");
  });
  it("tells a drive that cannot be read from a broken driver", () => {
    const drive = all(incident(blue(0x1e, "0xffffffffc0000006"), { running: [CAPTURE] }));
    expect(drive).toMatch(/read its own data back[\s\S]*Check the drive/);
    expect(drive).not.toMatch(/x264|keep the card busy/);
    expect(all(incident(blue(0x1e, "0xffffffffc0000005")))).toContain("A driver did something");
  });
  it("tells whose file a program crashed in", () => {
    const fault = (module: string, program = "Holistic.exe") => explain(incident({ kind: "fault", program, module, code: "c0000005", offset: "1" })).text[0];
    expect(fault("amfrt64.dll", "ffmpeg.exe")).toBe("FFmpeg, which does the capturing, crashed in amfrt64.dll, a part of AMD's graphics driver. It touched memory that it may not use.");
    expect(fault("holistic.exe")).toContain("a mistake in Holistic");
    expect(fault("ntdll.dll")).toContain("a part of Windows");
    expect(fault("other.dll")).toContain("not a part of Holistic");
  });
  it("adds what Windows noted besides", () => {
    const text = all(incident(blue(0x124), { hardware: 2, resets: [{ at: AT, text: "141" }] }));
    expect(text).toMatch(/noted trouble with the graphics driver once[\s\S]*hardware errors \(2\)/);
  });
  it("has something to say and to try for everything", () => {
    const causes: CrashCause[] = [blue(1), { kind: "powerLoss", button: true }, { kind: "driverReset", code: "141" }, { kind: "driverReset", code: "4101" }, { kind: "panic", message: "x" }, { kind: "page", message: "x" }, { kind: "hang" }, { kind: "closed" }, { kind: "unknown" }];
    for (const c of causes) for (const version of ["0.3.0", ""]) {
      const e = explain(incident(c, { version }));
      expect(e.title && e.text[0] && e.advice[0]).toBeTruthy();
      expect(all(incident(c, { version }))).not.toMatch(/undefined|null|NaN|\bin \./);
    }
  });
});

describe("the report", () => {
  it("has the facts and nothing else", () => {
    expect(crashFacts(incident(blue(0x116, "0x1", "0x2"), { running: [CAPTURE], resets: [{ at: AT, text: "141" }] }))).toBe([
      "Crash: blue screen 0x116 VIDEO_TDR_FAILURE 0x1 0x2", "Holistic 0.3.0", "Windows 11 (26200)",
      "CPU: AMD Ryzen 7 7800X3D 8-Core Processor", "RAM: 32 GB", "GPU: AMD Radeon RX 9070 XT 16 GB driver 32.0.32031.5009 Adrenalin 26.12.1 12-13-2026",
      "Antivirus: Norton 360", "VPN: Norton VPN TAP-Adapter", `Active: ${CAPTURE}`, "Driver trouble: 141",
      "Last steps, with the time before the last one:", "3 min Start: 0.3.0", `5 s ${CAPTURE}`, "0 s FFmpeg ended by itself: code 0xc0000005, AcquireNextFrame failed",
    ].join("\n"));
  });
  it("fills in fields that the form has", () => {
    const p = Object.fromEntries(new URL(issueLink(crashReport(incident(blue(0x116), { running: [CAPTURE] }), "I was playing.")).url).searchParams);
    expect(p).toMatchObject({ template: "crash_report.yml", title: "Blue screen 0x116 VIDEO_TDR_FAILURE while capturing (AMD Radeon RX 9070 XT)" });
    expect(p["what-happened"]).toMatch(/^I was playing\.\n\n/);
    for (const id of Object.keys(p).filter((k) => !["template", "title"].includes(k))) expect(form).toContain(`id: ${id}\n`);
  });
  it("always fits into a link, and gives up old steps first", () => {
    const long = incident({ kind: "panic", message: "x:\\".repeat(66) }, {
      running: [CAPTURE, CAPTURE.replace("Replay buffer", "Recording"), "FFmpeg job 12: editor, h264_amf"], hardware: 99,
      resets: Array.from({ length: 40 }, () => ({ at: AT, text: "a1000001" })),
      steps: Array.from({ length: 8 }, (_, n) => ({ at: AT - n, text: `${n} ${"é, ".repeat(66)}` })),
      pc: { ...PC, gpus: [PC.gpus[0]!, { ...PC.gpus[0]!, name: "AMD Radeon(TM) Graphics" }], vpn: ["Norton VPN TAP-Adapter", "WireGuard Tunnel"] },
    });
    expect(issueLink(crashReport(long)).url.length).toBeLessThanOrEqual(LINK_LIMIT);
    const usual = incident(blue(0x116, "0xffffc988cc603000", "0xfffff80512345678", "0xffffffffc000009a", "0x4"), {
      running: [CAPTURE], resets: [{ at: AT, text: "141" }],
      steps: Array.from({ length: 8 }, (_, n) => ({ at: AT - (8 - n) * 1000, text: n % 2 ? CAPTURE : "FFmpeg ended by itself: code 0xc0000005, AcquireNextFrame failed: 887a0026" })),
    });
    const r = crashReport(usual, "Playing a game for an hour, then the screen went black.");
    expect(issueLink(r).whole).toBe(true);
    expect(r.diagnostics.split("\n").length).toBeGreaterThan(13);
    expect(r.diagnostics).toContain("0 s ");
  });
});
