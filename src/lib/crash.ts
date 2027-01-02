import type { Incident } from "./ipc";
import { issueLink, type Report } from "./report";

/** What usually lies behind a stop code of Windows. */
type Origin = "graphics" | "hardware" | "memory" | "driver" | "storage" | "windows";

/** Names as in Microsoft's list: https://learn.microsoft.com/windows-hardware/drivers/debugger/bug-check-code-reference2 */
const STOPS: Record<number, [name: string, origin: Origin]> = {
  0x0a: ["IRQL_NOT_LESS_OR_EQUAL", "driver"],
  0x1a: ["MEMORY_MANAGEMENT", "memory"],
  0x1e: ["KMODE_EXCEPTION_NOT_HANDLED", "driver"],
  0x3b: ["SYSTEM_SERVICE_EXCEPTION", "driver"],
  0x50: ["PAGE_FAULT_IN_NONPAGED_AREA", "memory"],
  0x7a: ["KERNEL_DATA_INPAGE_ERROR", "storage"],
  0x7e: ["SYSTEM_THREAD_EXCEPTION_NOT_HANDLED", "driver"],
  0x9f: ["DRIVER_POWER_STATE_FAILURE", "driver"],
  0xd1: ["DRIVER_IRQL_NOT_LESS_OR_EQUAL", "driver"],
  0xef: ["CRITICAL_PROCESS_DIED", "windows"],
  0xf7: ["DRIVER_OVERRAN_STACK_BUFFER", "driver"],
  0x101: ["CLOCK_WATCHDOG_TIMEOUT", "hardware"],
  0x109: ["CRITICAL_STRUCTURE_CORRUPTION", "memory"],
  0x10d: ["WDF_VIOLATION", "driver"],
  0x10e: ["VIDEO_MEMORY_MANAGEMENT_INTERNAL", "graphics"],
  0x113: ["VIDEO_DXGKRNL_FATAL_ERROR", "graphics"],
  0x116: ["VIDEO_TDR_FAILURE", "graphics"],
  0x117: ["VIDEO_TDR_TIMEOUT_DETECTED", "graphics"],
  0x119: ["VIDEO_SCHEDULER_INTERNAL_ERROR", "graphics"],
  0x124: ["WHEA_UNCORRECTABLE_ERROR", "hardware"],
  0x12b: ["FAULTY_HARDWARE_CORRUPTED_PAGE", "memory"],
  0x133: ["DPC_WATCHDOG_VIOLATION", "driver"],
  0x139: ["KERNEL_SECURITY_CHECK_FAILURE", "driver"],
  0x13a: ["KERNEL_MODE_HEAP_CORRUPTION", "driver"],
  0x154: ["UNEXPECTED_STORE_EXCEPTION", "storage"],
};

const WHY: Record<Origin, string> = {
  graphics: "The graphics driver stopped working, and Windows could not bring it back. The cause is the driver, the graphics card or its power supply.",
  hardware: "A part of the PC reported an error. That is mostly the processor, memory, graphics card or power supply, often because of overclocking, undervolting or a memory profile (EXPO or XMP).",
  memory: "Windows found wrong data in memory. Faulty memory or a memory profile that is too fast (EXPO or XMP) does that, and so does a broken driver.",
  driver: "A driver did something that Windows does not allow, or took too long. Windows' log does not name the driver.",
  storage: "Windows could not read its own data back. That points to the drive, its connection, or memory.",
  windows: "A part of Windows that it cannot do without ended. Damaged system files, a drive or a driver can cause that.",
};

const hex = (n: number) => `0x${n.toString(16).toUpperCase()}`;
const names = (list: string[]) => (list.length < 2 ? list.join("") : `${list.slice(0, -1).join(", ")} and ${list.at(-1)}`);
const times = (n: number) => (n === 1 ? "once" : `${n} times`);

function originOf(code: number, params: string[]): Origin | undefined {
  // Under 0x1E, this first value means: a page could not be read from the drive.
  if (code === 0x1e && /c0000006$/i.test(params[0] ?? "")) return "storage";
  return STOPS[code]?.[1];
}

/** Whose file a program crashed in. */
function owner(module: string, program: string): string {
  const m = module.toLowerCase();
  if (m === program.toLowerCase()) return m === "holistic.exe" ? "in its own code. That is a mistake in Holistic" : "in its own code";
  if (/^(amd|ati|amf)/.test(m)) return `in ${module}, a part of AMD's graphics driver`;
  if (/^nv/.test(m)) return `in ${module}, a part of NVIDIA's graphics driver`;
  if (/^(ntdll|kernelbase|kernel32|ucrtbase|combase|user32|win32u)\.dll$/.test(m)) return `in ${module}. That is a part of Windows, and mostly only the place where somebody else's mistake shows`;
  return module && m !== "unknown" ? `in ${module}, which is not a part of Holistic` : "in a place that Windows could not name";
}

const GRAPHICS_DRIVER = /^(amd|ati|amf|nv)/i;
const onGraphics = ({ cause: c, resets }: Incident) =>
  c.kind === "driverReset" || (c.kind === "blueScreen" && originOf(c.code, c.params) === "graphics") || (c.kind === "fault" && GRAPHICS_DRIVER.test(c.module)) || resets.length > 0;
const capturing = (i: Incident) => i.running.some((r) => /^(Replay buffer|Recording|Capture test|Encoder test|FFmpeg job)/.test(r));
const pcDown = (i: Incident) => i.cause.kind === "blueScreen" || i.cause.kind === "powerLoss";

/** Security programs other than the one in Windows. They bring drivers of their own and can end or lock up programs. */
const guards = (i: Incident) => i.pc.antivirus.filter((a) => !/defender/i.test(a));

/** In a few words, for the list and as a title. */
export function headline(i: Incident): string {
  const c = i.cause;
  switch (c.kind) {
    case "blueScreen": return `Blue screen ${hex(c.code)}${STOPS[c.code] ? ` ${STOPS[c.code]![0]}` : ""}`;
    case "powerLoss": return c.button ? "The PC was switched off with the power button" : "The PC froze or lost power";
    case "driverReset": return "The graphics driver crashed";
    case "fault": return `${c.program.toLowerCase() === "ffmpeg.exe" ? "FFmpeg" : "Holistic"} crashed${GRAPHICS_DRIVER.test(c.module) ? " in the graphics driver" : ""}`;
    case "panic": return "Holistic ran into an error";
    case "page": return "Holistic's window crashed";
    case "hang": return "Holistic stopped responding";
    default: return "Holistic was ended from outside";
  }
}

function why(i: Incident): string {
  const c = i.cause;
  switch (c.kind) {
    case "blueScreen": {
      const origin = originOf(c.code, c.params);
      return origin ? WHY[origin] : "Windows stopped itself because of an error deep in the system, and this is its code for it.";
    }
    case "powerLoss":
      return c.button
        ? "The power button was used, so the PC was probably frozen. Windows noted no reason, as it could not write any more."
        : "Windows was cut off in the middle and could not write down a reason. That is what a power cut, a power supply that gives up under load, overheating, a hard freeze or the reset button look like. It was no ordinary blue screen.";
    case "driverReset":
      return c.code === "141"
        ? "One part of the graphics card, such as its video encoder, did not answer in time. Windows restarted it."
        : "The graphics card did not answer in time, so Windows restarted its driver. If that happens too often within a minute, Windows stops with a blue screen.";
    case "fault": {
      const what = { c0000005: " It touched memory that it may not use.", c0000409: " It stopped itself after a serious error.", c00000fd: " It ran out of stack memory." }[c.code.toLowerCase()] ?? "";
      const who = c.program.toLowerCase() === "ffmpeg.exe" ? "FFmpeg, which does the capturing, crashed" : "Holistic crashed";
      return `${who} ${owner(c.module, c.program)}.${what}`;
    }
    case "panic": return "This is a mistake in Holistic itself. The report has the place in the code.";
    case "page": return "WebView2, the part of Windows that draws Holistic's window, ended. Recordings and the replay buffer do not depend on it.";
    case "hang": return "Holistic did not react any more, and it was closed.";
    case "closed": {
      const g = guards(i);
      return `Windows noted no crash, so another program ended Holistic: the Task Manager, a cleaning tool, or ${g.length ? names(g) : "an antivirus program"}.`;
    }
    case "unknown": return "Holistic ended without closing down, and Windows' log could not be read.";
  }
}

/** The stop code points away from the graphics card. */
const elsewhere = ({ cause: c }: Incident) => c.kind === "blueScreen" && ["storage", "memory", "windows"].includes(originOf(c.code, c.params) ?? "");

/** What Holistic had to do with it, as far as that is known. */
function part(i: Incident): string {
  if (!i.version) return "This comes from Windows' own log. Whether Holistic was running at that time is not known.";
  if (!pcDown(i) && i.cause.kind !== "driverReset") return "";
  const busy = i.running.length > 0;
  if (!capturing(i)) return `Holistic was ${busy ? "busy with something else" : "open, but it was not capturing anything"}, so it probably has little to do with this.`;
  return `Holistic was using the graphics card at that moment. It has no driver of its own, so it cannot crash Windows by itself.${elsewhere(i) ? "" : " But capturing and encoding keep the card busy, and that can bring out a fault in the driver or the card."}`;
}

function more(i: Incident): string[] {
  const out: string[] = [];
  if (i.resets.length && i.cause.kind !== "driverReset") out.push(`In the same run, Windows had already noted trouble with the graphics driver ${times(i.resets.length)}.`);
  if (i.hardware) out.push(`Around that time, Windows also noted hardware errors (${i.hardware}). Those come from the PC itself, not from a program.`);
  return out;
}

function advice(i: Incident): string[] {
  const c = i.cause, out: string[] = [], g = guards(i);
  const origin = c.kind === "blueScreen" ? originOf(c.code, c.params) : undefined;
  const maker = i.pc.gpus.some((x) => /nvidia|geforce/i.test(x.name)) ? "NVIDIA" : i.pc.gpus.some((x) => /amd|radeon/i.test(x.name)) ? "AMD" : "the maker";
  if (onGraphics(i)) out.push(`Install the newest graphics driver from ${maker}. If the crashes began after a driver update, go back to the version before it.`);
  if (origin === "storage") out.push("Check the drive with its maker's tool, and keep a backup of what matters.");
  if (origin === "memory") out.push("Run Windows Memory Diagnostic from the Start menu.");
  if (capturing(i) && (onGraphics(i) || (pcDown(i) && !elsewhere(i)))) out.push("As a test, choose “x264 (CPU)” as the encoder in Capture. If the crashes stop, the card's video encoder or its driver is to blame.");
  if (pcDown(i) && (c.kind === "powerLoss" || origin !== "driver")) out.push("Switch off overclocking and undervolting, and EXPO or XMP in the BIOS, until you know more.");
  if (c.kind === "powerLoss") out.push("Check the power cables of the graphics card, and the temperatures while you play.");
  if ((origin === "driver" || origin === "windows") && (g.length || i.pc.vpn.length)) out.push(`${names([...g, ...i.pc.vpn])} ${g.length + i.pc.vpn.length > 1 ? "bring drivers of their own. Update them" : "brings a driver of its own. Update it"}, or uninstall for a day as a test. Microsoft Defender then takes over.`);
  else if (origin === "driver") out.push("Update the drivers from your mainboard's maker, and the graphics driver.");
  if (c.kind === "closed") out.push(g.length ? `Look for Holistic.exe and ffmpeg.exe in the history or quarantine of ${names(g)}. If they are there, restore them and report a false alarm to its maker.` : "If you did not end it yourself, look for Holistic.exe and ffmpeg.exe in the protection history of Windows Security.");
  if (c.kind === "page") out.push("Update Microsoft Edge and its WebView2, and the graphics driver.");
  if (c.kind === "fault" && g.length && !onGraphics(i)) out.push(`${names(g)} can interfere with programs that it does not know. Look in its history for Holistic.exe and ffmpeg.exe.`);
  out.push(i.version ? "Report it, also if one of these helps. Each report shows better what sets it off." : "If Holistic was running at that time, report it.");
  return out;
}

/** `title` is plain and short, `what` more exact. */
export interface Explanation { title: string; what: string; /** One paragraph each. */ text: string[]; advice: string[] }

export const explain = (i: Incident): Explanation => ({ title: pcDown(i) ? "Your PC crashed" : headline(i), what: headline(i), text: [why(i), part(i), ...more(i)].filter(Boolean), advice: advice(i) });

/** The cause in the words of Windows, for whoever reads the report. */
function technical({ cause: c }: Incident): string {
  switch (c.kind) {
    case "blueScreen": return [`blue screen ${hex(c.code)}`, STOPS[c.code]?.[0], ...c.params].filter(Boolean).join(" ");
    case "powerLoss": return `no stop code${c.button ? " and power button used" : ""}`;
    case "driverReset": return `driver reset ${c.code}`;
    case "fault": return `${c.program} in ${c.module} code ${c.code} offset ${c.offset || "0"}`;
    case "panic": case "page": return `${c.kind} ${c.message}`;
    default: return c.kind;
  }
}

/** `12 s` or `3 min` before the end. */
const before = (ms: number) => (ms < 120_000 ? `${Math.max(0, Math.round(ms / 1000))} s` : ms < 7_200_000 ? `${Math.round(ms / 60_000)} min` : `${Math.round(ms / 3_600_000)} h`);

/** Everything a crash report says about the PC and about Holistic. Only what is listed here: no folders, names, window titles or clips. */
export function crashFacts(i: Incident, steps = i.steps.length): string {
  const end = i.steps.at(-1)?.at ?? i.at;
  const shown = steps ? i.steps.slice(-steps) : [];
  return [
    `Crash: ${technical(i)}`,
    `Holistic ${i.version || "not known to be running"}`,
    i.os,
    `CPU: ${i.pc.cpu}`,
    `RAM: ${i.pc.ramGb} GB`,
    ...i.pc.gpus.map((g) => `GPU: ${[g.name, g.vramGb && `${g.vramGb} GB`, `driver ${g.driver}`, g.adrenalin && `Adrenalin ${g.adrenalin}`, g.date].filter(Boolean).join(" ")}`),
    `Antivirus: ${i.pc.antivirus.join(" ") || "none"}`,
    i.pc.vpn.length && `VPN: ${i.pc.vpn.join(" ")}`,
    i.version && `Active: ${i.running.join("; ") || "nothing"}`,
    i.resets.length && `Driver trouble: ${i.resets.slice(-5).map((r) => r.text).join(" ")}${i.resets.length > 5 ? ` and ${i.resets.length - 5} more` : ""}`,
    i.hardware && `Hardware errors: ${i.hardware}`,
    shown.length && "Last steps, with the time before the last one:",
    ...shown.map((s) => `${before(end - s.at)} ${s.text.length > 110 ? `${s.text.slice(0, 109)}…` : s.text}`),
  ].filter(Boolean).join("\n");
}

/** With as many steps as fit into a link. `note` is what the user adds. */
export function crashReport(i: Incident, note = ""): Report {
  const gpu = i.pc.gpus[0]?.name;
  const title = `${headline(i)}${capturing(i) ? " while capturing" : ""}${gpu ? ` (${gpu})` : ""}`;
  const text = [note.trim(), why(i), ...more(i)].filter(Boolean).join("\n\n");
  const make = (steps: number): Report => ({ kind: "crash", title, text, diagnostics: crashFacts(i, steps) });
  let steps = i.steps.length;
  while (steps > 0 && !issueLink(make(steps)).whole) steps--;
  return make(steps);
}
