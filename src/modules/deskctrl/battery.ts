import type { Batteries, Battery, DeskChange, DeskPart, Setup } from "../../lib/ipc";
import type { Profile } from "./profile";

export type Level = "unknown" | "low" | "fair" | "good";
export const LOW = 20;
export const level = (percent: number | null): Level => (percent === null ? "unknown" : percent <= LOW ? "low" : percent <= 45 ? "fair" : "good");

/** A device and when it was looked at. */
export type Shown = Battery & { at: number };

/** The device to show for a kind: one with a level if there is any. The list comes sorted that way. */
export const pick = <T extends Battery>(list: T[], kind: Battery["kind"]): T | undefined => list.find((b) => b.kind === kind);

/** A look that only asked Windows must not wipe out what a device itself said before. */
export function merge(before: Shown[], now: Batteries): Shown[] {
  return now.devices.map((d) => {
    const old = before.find((b) => b.kind === d.kind && b.model === d.model && b.name === d.name && b.connection === d.connection);
    return d.percent === null && old && old.check !== "skipped" ? { ...old, app: d.app } : { ...d, at: now.readMs };
  });
}

export const link = (b: Battery) => b.link || (b.connection === "bluetooth" ? "Bluetooth" : "USB or wireless receiver");
export const charge = (b: Battery) => (b.charging === null ? "Charging state not reported" : b.charging ? "Charging" : "On battery");

export interface Badge { text: string; tone: "good" | "warn" | "accent" | "neutral"; title: string }
export const SUPPORT: Record<Battery["support"], Badge> = {
  verified: { text: "Verified", tone: "good", title: "Everything Holistic offers for this model was tried out on a real one." },
  partial: { text: "Partial", tone: "accent", title: "Some of what Holistic offers for this model was not tried out on a real one." },
  readOnly: { text: "Read-Only", tone: "accent", title: "Holistic can read from this model and changes nothing on it." },
  unsupported: { text: "Unsupported", tone: "neutral", title: "Holistic does not know how to talk to this model." },
};

/** Where the level comes from, how far the device is supported, and which other program is there for it. */
export function badges(b: Battery, retrying: boolean, openRgb: boolean): Badge[] {
  const out: Badge[] = [];
  const add = (text: string, tone: Badge["tone"], title: string) => out.push({ text, tone, title });
  if (b.percent !== null && b.check === "read") add("Direct HID (No OEM App)", "good", "The device itself said so, without its maker's software.");
  else if (b.percent !== null) add("Windows/BLE", "good", "Windows knows the level, mostly over Bluetooth.");
  else if (b.check === "asleep") add(retrying ? "Asleep / Retrying" : "Asleep", "warn", "The receiver is there, but the device does not answer.");
  else add("Not exposed by Windows", "warn", "Windows has no battery level for this device.");
  if (b.percent === null && b.last) add("Last Known", "neutral", "From an earlier look, not from now.");
  // A device that Windows reads needs no support of ours.
  if (b.talks || b.percent === null) out.push(b.talks ? { ...SUPPORT[b.support], title: `${SUPPORT[b.support].title} ${b.note}`.trim() } : SUPPORT[b.support]);
  if (b.app) add("OEM App Installed", "neutral", `${b.app.name} is on this PC${b.app.running ? " and running" : ""}.`);
  else if (b.talks) add("Standalone HID", "neutral", "Works without the maker's software, which was not found on this PC.");
  if (openRgb) add("OpenRGB Available", "neutral", "OpenRGB controls the lights of this device.");
  return out;
}

/** Why there is no level. Never as if Holistic were broken. */
export function reason(b: Battery, asked: boolean, paused: string | null): string {
  switch (b.check) {
    case "silent": return "It has a battery report but did not answer. Wake it up and read again.";
    case "asleep": return "It does not answer, so it is probably asleep. Move it to wake it up.";
    case "inUse": return `Another program holds it${b.app?.running ? `, probably ${b.app.name}` : ""}. Close that and read again.`;
    case "locked": return b.detail;
    case "absent": return b.detail || `It offers no battery report that can be read.${b.note && !b.talks ? ` ${b.note}` : ""}`;
    case "read": return "";
  }
  if (asked && paused) return `The HID check is paused ${paused}.`;
  if (asked && b.app?.running) return `${b.app.name} is running and may be using it. Read again to ask anyway.`;
  if (b.talks) return "Windows gets no level from it. Holistic can ask the device itself.";
  return b.note || (b.connection === "bluetooth" ? "The device has not told Windows its level." : "Windows gets levels over Bluetooth, hardly ever over USB.");
}

const seconds = (s: number) => (s % 60 ? `${s} seconds` : s === 60 ? "1 minute" : `${s / 60} minutes`);
export const SLEEP_TIMES = [60, 120, 180, 300, 600, 900];
/** The usual times within what the device allows, and the one it is set to. */
export function sleepOptions(s: Setup) {
  const [min, max] = s.sleepRange ?? [0, 0];
  const list = new Set(SLEEP_TIMES.filter((t) => t >= min && t <= max));
  if (s.sleepSeconds !== null) list.add(s.sleepSeconds);
  return [...list].sort((a, b) => a - b).map((value) => ({ value, label: seconds(value) }));
}

/** One line of the confirmation: what it is, what it is now and what it will be. */
export function describe(c: DeskChange, s: Setup): { name: string; from: string; to: string } {
  const say = (v: number | null, f: (n: number) => string) => (v === null ? "unknown" : f(v));
  switch (c.what) {
    case "dpi": return { name: "DPI", from: say(s.dpi, String), to: String(c.value) };
    case "polling": return { name: "Polling rate", from: say(s.pollingHz, (v) => `${v} Hz`), to: `${c.value} Hz` };
    case "sleep": return { name: "Sleeps after", from: say(s.sleepSeconds, seconds), to: seconds(c.value) };
    case "profile": return { name: "Profile", from: say(s.profile, (v) => String(v + 1)), to: String(c.value + 1) };
  }
}

/** What a device is set to now, for the changes that would make a difference. */
const now = (c: DeskChange, s: Setup) => ({ dpi: s.dpi, polling: s.pollingHz, sleep: s.sleepSeconds, profile: s.profile })[c.what];
export const changed = (wanted: DeskChange[], s: Setup) => wanted.filter((c) => s.can[c.what] === "write" && now(c, s) !== c.value);

export const takesDpi = (s: Setup, v: number) => s.dpiSteps.some((r) => v >= r.min && v <= r.max && (v - r.min) % r.step === 0);
/** What a software profile asks of a device, as far as that can do it. */
export function changesFor(p: Profile, s: Setup): DeskChange[] {
  const dpi = p.dpiStages[p.activeDpi] ?? p.dpiStages[0] ?? 0;
  const wanted: DeskChange[] = [];
  if (takesDpi(s, dpi)) wanted.push({ what: "dpi", value: dpi });
  if (s.pollingOptions.includes(p.pollingHz)) wanted.push({ what: "polling", value: p.pollingHz });
  return changed(wanted, s);
}

const hex = (n: number) => n.toString(16).toUpperCase().padStart(4, "0");
export const usage = (p: DeskPart) => `${hex(p.usagePage)}:${hex(p.usage)}`;
export function finding(p: DeskPart): string {
  if (!p.sizes) return "Keyboard or mouse input, not opened";
  if (p.sizes.battery) return "Battery in the USB standard's report";
  switch (p.sizes.private?.answer) {
    case "empty": return `Maker's own report, ${p.sizes.private.bytes} bytes, all 0`;
    case "refused": return `Maker's own report, ${p.sizes.private.bytes} bytes, refuses to be read`;
    case "unknown": return p.sizes.content;
    default: return "Nothing to read";
  }
}
export function verdict(parts: DeskPart[]): string {
  if (!parts.length) return "The keyboard is not connected.";
  if (parts.some((p) => p.sizes?.battery)) return "It has a standard battery report. Read the levels again to see it.";
  if (parts.some((p) => p.sizes?.private?.answer === "unknown")) return "Its own report holds data. Comparing two lists, one with a full and one with a low battery, can show which byte is the level.";
  if (parts.some((p) => p.sizes?.private?.answer === "empty")) return "No battery report. The only one that can be read stays empty until AULA's software sends a command, so there is no byte to map.";
  return "No report that can be read.";
}
/** For sharing in an issue. Has no serial number or anything else about the person. */
export const asText = (parts: DeskPart[]) =>
  ["AULA F75 HE 38A6:2729", "Part | Usage | Input | Output | Feature | Found", ...parts.map((p) => [p.name, usage(p), p.sizes?.input ?? "-", p.sizes?.output ?? "-", p.sizes?.feature ?? "-", finding(p)].join(" | ")), verdict(parts)].join("\n");
