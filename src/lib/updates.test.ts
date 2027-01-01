import { beforeEach, describe, expect, it, vi } from "vitest";

const plugin = vi.hoisted(() => ({ check: vi.fn(), relaunch: vi.fn() }));
const api = vi.hoisted(() => ({ prepareUpdate: vi.fn(), capture: { setReplay: vi.fn(() => Promise.resolve()) } }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: plugin.check }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: plugin.relaunch }));
vi.mock("./ipc", () => ({ api }));

const { useApp } = await import("./store");
const { checkForUpdates, checkOnStart, installUpdate, problem, useUpdates } = await import("./updates");
const now = () => useUpdates.getState();
const update = () => ({
  version: "0.3.0", body: " Faster \n", install: vi.fn(() => Promise.resolve()),
  download: vi.fn((on: (e: unknown) => void) => { on({ event: "Started", data: { contentLength: 100 } }); on({ event: "Progress", data: { chunkLength: 40 } }); return Promise.resolve(); }),
});

beforeEach(() => {
  vi.clearAllMocks();
  useUpdates.setState({ phase: "idle", version: "", error: "", progress: null });
  useApp.setState({ policy: { updateChecks: true } as never, toasts: [] });
  api.prepareUpdate.mockResolvedValue(false);
});

describe("looking for an update", () => {
  it("tells apart new, current and failed", async () => {
    plugin.check.mockResolvedValueOnce(null);
    expect(await checkForUpdates()).toBe(false);
    expect(now()).toMatchObject({ phase: "current", version: "" });
    plugin.check.mockRejectedValueOnce("error sending request for url (https://github.com/…)");
    expect(await checkForUpdates()).toBe(false);
    expect(now()).toMatchObject({ phase: "failed", error: "GitHub could not be reached. Check your internet connection." });
    plugin.check.mockResolvedValueOnce(update());
    expect(await checkForUpdates()).toBe(true);
    expect(now()).toMatchObject({ phase: "available", version: "0.3.0", notes: "Faster", error: "" });
  });
  it("asks nobody at the start in Eco Mode or when switched off", async () => {
    useApp.setState({ policy: { updateChecks: false } as never });
    await checkOnStart();
    expect(plugin.check).not.toHaveBeenCalled();
  });
  it("is quiet at the start unless there is something new", async () => {
    plugin.check.mockRejectedValueOnce("offline");
    await checkOnStart();
    expect(useApp.getState().toasts).toEqual([]);
    plugin.check.mockResolvedValueOnce(update());
    await checkOnStart();
    expect(useApp.getState().toasts.map((t) => t.text)).toEqual(["Holistic 0.3.0 is available. You find it in Settings, under General."]);
  });
});

describe("installing", () => {
  const ready = async () => { const u = update(); plugin.check.mockResolvedValueOnce(u); await checkForUpdates(); return u; };
  it("downloads, settles what runs, then installs", async () => {
    const u = await ready();
    await installUpdate();
    expect(now()).toMatchObject({ phase: "installing", progress: 0.4 });
    expect(api.prepareUpdate.mock.invocationCallOrder[0]).toBeLessThan(u.install.mock.invocationCallOrder[0]!);
  });
  it("waits for a recording and does not download twice", async () => {
    const u = await ready();
    api.prepareUpdate.mockRejectedValueOnce("A recording is running. Stop it first, then install the update.");
    await installUpdate();
    expect(u.install).not.toHaveBeenCalled();
    expect(now()).toMatchObject({ phase: "available", error: "A recording is running. Stop it first, then install the update." });
    await installUpdate();
    expect(u.download).toHaveBeenCalledTimes(1);
    expect(u.install).toHaveBeenCalledTimes(1);
  });
  it("turns the replay buffer on again if the installer does not start", async () => {
    const u = await ready();
    api.prepareUpdate.mockResolvedValueOnce(true);
    u.install.mockRejectedValueOnce("Access is denied.");
    await installUpdate();
    expect(api.capture.setReplay).toHaveBeenCalledWith(true);
    expect(now()).toMatchObject({ phase: "available", error: "Access is denied." });
  });
});

it("explains problems in one sentence", () => {
  const check = (e: string) => problem(e, "check"), install = (e: string) => problem(e, "install");
  for (const e of ["Could not fetch a valid release JSON from the remote", "error decoding response body", "missing field `version`", "None of the fallback platforms `[\"windows-x86_64-nsis\"]` were found in the response `platforms` object"]) expect(check(e)).toContain("no update information");
  for (const e of ["The signature verification failed", "The signature was created with a different key than the one provided", "The update was signed for version 0.1.0 but the update endpoint announced version 9.0.0."]) expect(install(e)).toContain("nothing was installed");
  expect(install("`Download request failed with status: 404 Not Found`")).toContain("did not hand out");
  expect(check("something new")).toBe("The check did not work. Try again later.");
});
