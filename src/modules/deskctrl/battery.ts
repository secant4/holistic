import type { Battery } from "../../lib/ipc";

export type Level = "unknown" | "low" | "fair" | "good";
export const LOW = 20;
export const level = (percent: number | null): Level => (percent === null ? "unknown" : percent <= LOW ? "low" : percent <= 45 ? "fair" : "good");

/** The device to show for a kind: one with a level if there is any. The list comes sorted that way. */
export const pick = (list: Battery[], kind: Battery["kind"]): Battery | undefined => list.find((b) => b.kind === kind);

/** Devices that are known to keep their level to the maker's software. By USB vendor and product. */
const KNOWN: Record<string, { name: string; link: string; why: string }> = {
  "1532:00C0": { name: "Razer Viper V3 Pro", link: "USB cable", why: "Razer shares the level only with Synapse." },
  "1532:00C1": { name: "Razer Viper V3 Pro", link: "Wireless receiver", why: "Razer shares the level only with Synapse." },
  "38A6:2729": { name: "AULA F75 HE", link: "USB", why: "AULA shares the level only with its own software. Over Bluetooth, Windows may show it." },
};
export const displayName = (b: Battery) => KNOWN[b.model]?.name ?? b.name;
export const link = (b: Battery) => KNOWN[b.model]?.link ?? (b.connection === "bluetooth" ? "Bluetooth" : "USB or wireless receiver");
export const charge = (b: Battery) => (b.charging === null ? "Not reported" : b.charging ? "Charging" : "On battery");

export interface Status { badge: string; tone: "good" | "warn"; text: string }
/** What the badge says, and why. Never a made-up level. */
export function status(b: Battery): Status {
  if (b.percent !== null) return { badge: "Battery Telemetry", tone: "good", text: b.check === "read" ? "Read from the device" : "From Windows" };
  const why = KNOWN[b.model]?.why ?? "The device does not share its level.";
  if (b.check === "silent") return { badge: "No answer", tone: "warn", text: "The device has a battery report but did not answer. Wake it up and read again." };
  if (b.check === "absent") return { badge: "Not exposed by Windows or USB", tone: "warn", text: why };
  return { badge: "Not exposed by Windows", tone: "warn", text: why };
}
