import { beforeEach, describe, expect, it, vi } from "vitest";
import { ecoAttributes } from "./eco";
import type { Job, Policy, Settings } from "./ipc";

const { saveSettings, copyExport } = vi.hoisted(() => ({ saveSettings: vi.fn(), copyExport: vi.fn() }));
vi.mock("./ipc", () => ({ api: { saveSettings, editor: { copyExport }, setActiveView: () => Promise.resolve() } }));
const { useApp } = await import("./store");

const settings = { general: { ecoMode: false, transparency: true, railCollapsed: false }, home: { tourSeen: false } } as unknown as Settings;
const policy = (eco: boolean) => ({ eco, blur: !eco, animations: !eco, exportWorkers: eco ? 1 : 2 }) as Policy;

beforeEach(() => {
  saveSettings.mockReset();
  useApp.setState({ settings, policy: policy(false), toasts: [], trims: {} });
});

describe("Messages", () => {
  const clip = { path: "x.mp4", seconds: 30, game: "Deadlock", shown: false };
  it("leaves a clip alone that was already announced over the game", () => {
    useApp.setState({ clipped: null });
    useApp.getState().clipSaved({ ...clip, shown: true });
    expect(useApp.getState().clipped).toBeNull();
    useApp.getState().clipSaved(clip);
    expect(useApp.getState().clipped).toMatchObject({ seconds: 30, game: "Deadlock" });
  });
  it("copies an export once, and only if that was wanted", async () => {
    copyExport.mockResolvedValue("file");
    useApp.setState({ copyWhenDone: ["a"] });
    const done = (id: string) => useApp.getState().exportDone({ id, label: "Ace" } as Job);
    done("b");
    done("a");
    await vi.waitFor(() => expect(useApp.getState().toasts).toHaveLength(2));
    expect(copyExport.mock.calls).toEqual([["a"]]);
    expect(useApp.getState().copyWhenDone).toEqual([]);
    expect(useApp.getState().toasts.map((t) => t.text)).toEqual(["Exported Ace", "Copied to clipboard — ready to paste in Discord"]);
  });
});

describe("Guided tour", () => {
  it("starts at Home and is remembered once it ends", async () => {
    saveSettings.mockImplementation(async (s: Settings) => ({ settings: s, policy: policy(false), warnings: [] }));
    useApp.setState({ view: "capture", tour: false });
    useApp.getState().startTour();
    expect([useApp.getState().view, useApp.getState().tour]).toEqual(["home", true]);
    useApp.getState().endTour();
    await vi.waitFor(() => expect(saveSettings).toHaveBeenCalledOnce());
    expect([useApp.getState().tour, useApp.getState().settings!.home.tourSeen]).toEqual([false, true]);
    useApp.getState().endTour();
    expect(saveSettings).toHaveBeenCalledOnce();
  });
});

describe("Quick trim progress", () => {
  const update = { clipId: 7, state: "running", progress: 0.4, name: null, error: null } as const;
  it("is kept per clip and ends with a message", () => {
    const { trimUpdate } = useApp.getState();
    trimUpdate(update);
    trimUpdate({ ...update, clipId: 8 });
    expect(useApp.getState().trims).toEqual({ 7: 0.4, 8: 0.4 });
    trimUpdate({ ...update, state: "done", progress: 1, name: "ace_trim" });
    trimUpdate({ ...update, clipId: 8, state: "failed", error: "disk full" });
    expect(useApp.getState().trims).toEqual({});
    expect(useApp.getState().toasts.map((t) => [t.kind, t.text])).toEqual([["info", "Saved ace_trim"], ["error", "Trim failed: disk full"]]);
  });
});

describe("Eco Mode propagation", () => {
  it("stores the policy the backend computed", async () => {
    saveSettings.mockImplementation(async (s: Settings) => ({ settings: s, policy: policy(s.general.ecoMode), warnings: [] }));
    await useApp.getState().update((s) => void (s.general.ecoMode = true));
    expect(useApp.getState().settings?.general.ecoMode).toBe(true);
    expect(useApp.getState().policy).toMatchObject({ eco: true, exportWorkers: 1, blur: false });
    expect(settings.general.ecoMode).toBe(false);
  });

  it("rolls back and reports a failed save", async () => {
    saveSettings.mockRejectedValue("disk full");
    await useApp.getState().update((s) => void (s.general.ecoMode = true));
    expect(useApp.getState().settings?.general.ecoMode).toBe(false);
    expect(useApp.getState().toasts[0]).toMatchObject({ kind: "error", text: "disk full" });
  });

  it("keeps the newest change when saves overlap", async () => {
    saveSettings.mockImplementation(async (s: Settings) => ({ settings: structuredClone(s), policy: policy(s.general.ecoMode), warnings: [] }));
    const a = useApp.getState().update((s) => void (s.general.ecoMode = true));
    const b = useApp.getState().update((s) => void (s.general.railCollapsed = true));
    await Promise.all([a, b]);
    expect(useApp.getState().settings?.general).toMatchObject({ ecoMode: true, railCollapsed: true });
  });

  it("maps policy to styling, and honours reduced motion", () => {
    expect(ecoAttributes(policy(false), false)).toEqual({ eco: "false", glass: "blur", motion: "full" });
    expect(ecoAttributes(policy(true), false)).toEqual({ eco: "true", glass: "solid", motion: "reduced" });
    expect(ecoAttributes(policy(false), true).motion).toBe("reduced");
  });
});
