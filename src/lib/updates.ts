import type { Update } from "@tauri-apps/plugin-updater";
import { create } from "zustand";
import { api } from "./ipc";
import { beforeClose, useApp } from "./store";

interface Updates {
  phase: "idle" | "checking" | "current" | "failed" | "available" | "downloading" | "installing";
  /** The newer version, once one was found. */
  version: string;
  notes: string;
  /** From 0 to 1. Null if the size is not known. */
  progress: number | null;
  error: string;
  checkedMs: number | null;
}
const START: Updates = { phase: "idle", version: "", notes: "", progress: null, error: "", checkedMs: null };
export const useUpdates = create<Updates>(() => START);
const set = useUpdates.setState;

let found: Update | null = null;
let downloaded = false;

/** One calm sentence for what went wrong. The plugin reports plain text. */
export function problem(error: unknown, during: "check" | "install"): string {
  const e = String(error);
  if (/signature|signed|minisign/i.test(e)) return "The download does not carry Holistic's signature, so nothing was installed.";
  if (/valid release JSON|platforms|decoding|missing field|invalid type/i.test(e)) return "GitHub has no update information right now. Try again later.";
  if (/status: \d/i.test(e)) return "GitHub did not hand out the download. Try again later.";
  if (/sending request|timed? ?out|connect|dns|body/i.test(e)) return "GitHub could not be reached. Check your internet connection.";
  return during === "check" ? "The check did not work. Try again later." : e;
}

/** Asks GitHub once. Returns whether there is a newer version. */
export async function checkForUpdates(): Promise<boolean> {
  if (!["idle", "current", "failed"].includes(useUpdates.getState().phase)) return !!found;
  found = null;
  set({ ...START, phase: "checking" });
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    found = await check({ timeout: 15_000 });
    downloaded = false;
    set(found ? { phase: "available", version: found.version, notes: found.body?.trim() ?? "", checkedMs: Date.now() } : { phase: "current", checkedMs: Date.now() });
  } catch (e) {
    set({ phase: "failed", error: problem(e, "check") });
  }
  return !!found;
}

/** The only check without a click. Says something only if there is an update; being offline is no news. */
export async function checkOnStart() {
  if (!useApp.getState().policy?.updateChecks) return;
  if (await checkForUpdates()) useApp.getState().toast(`Holistic ${useUpdates.getState().version} is available. You find it in Settings, under General.`);
}

/** Downloads, lets everything that runs come to an end, and installs. Holistic closes on success and opens again. */
export async function installUpdate() {
  if (!found || useUpdates.getState().phase !== "available") return;
  let replay = false;
  set({ phase: "downloading", progress: downloaded ? 1 : null, error: "" });
  try {
    if (!downloaded) {
      let [size, got] = [0, 0];
      await found.download((e) => {
        if (e.event === "Started") size = e.data.contentLength ?? 0;
        if (e.event === "Progress") got += e.data.chunkLength;
        if (size) set({ progress: Math.min(1, got / size) });
      });
      downloaded = true;
    }
    await Promise.allSettled([...beforeClose].map((save) => save()));
    replay = await api.prepareUpdate();
    set({ phase: "installing" });
    await found.install();
    // On Windows the line above ends the program, and the installer starts the new version. This is for other systems.
    await (await import("@tauri-apps/plugin-process")).relaunch();
  } catch (e) {
    set({ phase: "available", error: problem(e, "install") });
    if (replay) await api.capture.setReplay(true).catch(() => {});
  }
}
