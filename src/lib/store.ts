import { create } from "zustand";
import { useShallow } from "zustand/react/shallow";
import type { Tab } from "../modules/settings/entries";
import { api, type CaptureStatus, type ClipSaved, type Incident, type Job, type Policy, type Sample, type Settings, type TrimUpdate, type ViewId } from "./ipc";

export interface Toast { id: number; kind: "info" | "error"; text: string }

interface AppStore {
  settings: Settings | null;
  policy: Policy | null;
  view: ViewId;
  capture: CaptureStatus | null;
  sample: Sample | null;
  queue: number;
  /** Progress (0 to 1) of running quick trims, by the clip being trimmed. */
  trims: Record<number, number>;
  toasts: Toast[];
  /** The replay that was just saved, while its message is showing. */
  clipped: (ClipSaved & { id: number }) | null;
  /** Exports to put on the clipboard as soon as they are done. */
  copyWhenDone: string[];
  /** The crash that is being explained. `held`: the replay buffer stayed off because of it. */
  crash: { incident: Incident; held: boolean } | null;
  /** Counts up to play the opening animation again. */
  intro: number;
  /** The guided tour is running. */
  tour: boolean;
  /** File waiting to be opened by the editor ("Send to Editor"). */
  handoff: string | null;
  search: string;
  /** Settings tab to show. */
  tab: Tab;
  setView(view: ViewId): void;
  openSettings(tab: Tab): void;
  startTour(): void;
  endTour(): void;
  /** Apply a change to settings and persist it; the backend's cleaned-up copy wins. */
  update(change: (s: Settings) => void): Promise<void>;
  toast(text: string, kind?: Toast["kind"]): void;
  dismiss(id: number): void;
  trimUpdate(t: TrimUpdate): void;
  clipSaved(c: ClipSaved): void;
  exportDone(job: Job): void;
  sendToEditor(path: string): void;
}

let toastId = 0;
let saves: Promise<unknown> = Promise.resolve();

/** Work that must be written before the window goes away. Modules add theirs when they load. */
export const beforeClose = new Set<() => Promise<unknown>>([() => saves]);

export const useApp = create<AppStore>((set, get) => ({
  settings: null,
  policy: null,
  view: "home",
  capture: null,
  sample: null,
  queue: 0,
  trims: {},
  toasts: [],
  clipped: null,
  copyWhenDone: [],
  crash: null,
  intro: 0,
  tour: false,
  handoff: null,
  search: "",
  tab: "Appearance",
  setView: (view) => {
    set({ view, search: "" });
    void api.setActiveView(view).catch(() => {});
  },
  openSettings: (tab) => {
    set({ tab });
    get().setView("settings");
  },
  startTour: () => {
    get().setView("home");
    set({ tour: true });
  },
  endTour: () => {
    set({ tour: false });
    if (!get().settings?.home.tourSeen) void get().update((s) => void (s.home.tourSeen = true));
  },
  update: (change) => {
    const current = get().settings;
    if (!current) return Promise.resolve();
    const next = structuredClone(current);
    change(next);
    set({ settings: next });
    // Saves run in order, and only the newest one may write its result back.
    const run = saves.then(async () => {
      try {
        const saved = await api.saveSettings(next);
        if (get().settings === next) set({ settings: saved.settings });
        set({ policy: saved.policy });
        saved.warnings.forEach((w) => get().toast(w, "error"));
      } catch (e) {
        if (get().settings === next) set({ settings: current });
        get().toast(String(e), "error");
      }
    });
    saves = run;
    return run;
  },
  toast: (text, kind = "info") => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, kind, text }] }));
    setTimeout(() => get().dismiss(id), kind === "error" ? 8000 : 4000);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  trimUpdate: (t) => {
    const { [t.clipId]: _, ...rest } = get().trims;
    set({ trims: t.state === "running" ? { ...rest, [t.clipId]: t.progress } : rest });
    if (t.state === "done") get().toast(`Saved ${t.name}`);
    if (t.state === "failed") get().toast(`Trim failed: ${t.error}`, "error");
  },
  clipSaved: (c) => {
    if (c.shown) return;
    const id = ++toastId;
    set({ clipped: { ...c, id } });
    setTimeout(() => get().clipped?.id === id && set({ clipped: null }), 2600);
  },
  exportDone: (job) => {
    if (!get().copyWhenDone.includes(job.id)) return get().toast(`Exported ${job.label}`);
    set((s) => ({ copyWhenDone: s.copyWhenDone.filter((id) => id !== job.id) }));
    void copyExport(job.id);
  },
  sendToEditor: (path) => {
    set({ handoff: path });
    get().setView("editor");
  },
}));

/** Only these fields, so a component does not draw again when something else changes. */
export const usePick = <K extends keyof AppStore>(...keys: K[]) =>
  useApp(useShallow((s) => Object.fromEntries(keys.map((k) => [k, s[k]])) as Pick<AppStore, K>));

const COPIED = {
  file: "Copied to clipboard — ready to paste in Discord",
  path: "The file itself could not be copied, so its path is on the clipboard",
  revealed: "The clipboard is not available. Drag the file from this folder into Discord.",
};
export async function copyExport(id: string) {
  const how = await attempt(api.editor.copyExport(id));
  if (how) useApp.getState().toast(COPIED[how]);
}

/** Run an action and show any failure as a toast. Returns undefined when it failed. */
export async function attempt<T>(work: Promise<T>): Promise<T | undefined> {
  try {
    return await work;
  } catch (e) {
    useApp.getState().toast(String(e), "error");
    return undefined;
  }
}
