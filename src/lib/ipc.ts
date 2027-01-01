// The whole contract with the Rust side: every command and event, typed in one place.
// Shapes mirror the serde structs in src-tauri/src.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import type { Profile } from "../modules/deskctrl/profile";
import type { Timeline } from "../modules/editor/timeline";
import type { SmartFilter } from "../modules/snapback/filter";

export type ModuleId = "capture" | "editor" | "snapback" | "deskctrl" | "froobies";
/** What can be opened from the navigation and the start screen. */
export type AppId = ModuleId | "settings";
export type ViewId = AppId | "home";

export type Theme = "liquid" | "aurora" | "slate" | "obsidian" | "daylight" | "parchment" | "oled" | "contrast";
export type Layout = "rail" | "dock" | "focus";
export type RailPlacement = "left" | "right" | "top" | "bottom";
export type DockPlacement = "top" | "bottom";
export type SoundProfile = "pom" | "tactile" | "muted";
export type SourceKind = "game" | "desktop" | "browser" | "unknown";

export interface Settings {
  general: { ecoMode: boolean; transparency: boolean; railCollapsed: boolean; closeToTray: boolean; freeWindowInGame: boolean };
  modules: Record<ModuleId, boolean>;
  paths: {
    recordings: string; clips: string; proxies: string;
    exports: string; archive: string; ffmpeg: string; minFreeGb: number;
  };
  capture: {
    source: string; height: number; fps: number; encoder: string; rateMode: "cbr" | "cqp";
    bitrateKbps: number; cqp: number; desktopAudio: string; mic: string;
    replaySeconds: number; replayKbps: number; replayMemoryMb: number; replayPointer: boolean;
    clipBanner: boolean;
  };
  hotkeys: { record: string; clip: string };
  froobies: {
    pollMinutes: number; ecoPollMinutes: number; onlyWhenOpen: boolean;
    gamerpower: boolean; epic: boolean; cheapshark: boolean;
  };
  deskctrl: { hidEnabled: boolean; askBattery: boolean };
  resources: { sampleSeconds: number; maxExportWorkers: number };
  /** An empty accent means the theme's own. */
  appearance: { theme: Theme; accent: string; layout: Layout; railPlacement: RailPlacement; dockPlacement: DockPlacement; intro: boolean; glassOpacity: number };
  /** Names the page does not know are ignored. */
  home: { order: string[]; pinned: string[]; hidden: string[]; compact: boolean; tourSeen: boolean };
  /** Volume in percent. */
  sound: { enabled: boolean; volume: number; clicks: boolean; typing: boolean; profile: SoundProfile; chime: boolean };
}

export interface Policy {
  eco: boolean;
  froobiesPollMinutes: number | null;
  exportWorkers: number;
  thumbnails: boolean;
  backgroundWatchers: boolean;
  telemetrySeconds: number | null;
  /** null = DeskCtrl is not on screen. */
  foregroundPollSeconds: number | null;
  animations: boolean;
  blur: boolean;
}

export interface CaptureStatus {
  state: "idle" | "starting" | "recording" | "stopping" | "failed";
  startedMs: number | null;
  replayArmed: boolean;
  backend: string;
  encoder: string;
  error: string | null;
  lowSpace: boolean;
}

/** A saved replay. `shown`: the message is already on screen, outside this window. */
export interface ClipSaved { path: string; seconds: number; game: string; shown: boolean }

export interface CaptureSource { id: string; kind: "display" | "window" | "game"; label: string; available: boolean }

export interface AudioEndpoint { id: string; name: string }
export interface PreflightCheck { id: string; label: string; status: "ok" | "warn" | "fail"; detail: string }

export interface Clip {
  id: number; path: string; name: string; sizeBytes: number; createdMs: number;
  durationMs: number | null; width: number | null; height: number | null; fps: number | null;
  codec: string | null; audioStreams: number; partialHash: string; notes: string;
  sourceKind: SourceKind; /** The game, or whatever the user filed it under. */ gameName: string;
  rating: number; favorite: boolean; missing: boolean; tags: string[];
}
export type ClipPatch = Partial<Pick<Clip, "sourceKind" | "gameName" | "notes" | "rating" | "favorite" | "tags">>;
/** Where a quick trim has got to. `name` is the new clip, once there is one. */
export interface TrimUpdate { clipId: number; state: "running" | "done" | "failed"; progress: number; name: string | null; error: string | null }
export interface WatchDir { id: number; path: string; enabled: boolean }

export interface ImportedMedia {
  path: string; durationMs: number; width: number; height: number; fps: number;
  codec: string; audioStreams: number; proxyPath: string | null;
}
export type Preset = "discord10" | "discord25" | "high1080" | "archive1440";
export interface Job {
  id: string; kind: "export" | "proxy"; label: string;
  state: "queued" | "running" | "done" | "failed" | "cancelled";
  progress: number; outPath: string; encoder: string; error: string | null; sourcePath: string | null;
}
export interface ProjectSummary { id: string; name: string; updatedMs: number }

export interface Device {
  id: string; name: string; kind: "virtual" | "mouse" | "keyboard" | "combo";
  support: "softwareManaged" | "readOnly" | "unsupported";
  /** USB details; null for the software layer. */
  usb: { vid: number; pid: number; manufacturer: string } | null;
}
export interface Devices { hidCompiled: boolean; hidEnabled: boolean; devices: Device[] }

/** A level of null means nobody shares it. `charging` is null where it is not reported. `model` is like "1532:00C1". */
export interface Battery {
  name: string; model: string; kind: "mouse" | "keyboard"; connection: "bluetooth" | "usb"; percent: number | null; charging: boolean | null;
  /** What came of asking the device itself. Skipped: not wanted, or Windows had the level. */
  check: "skipped" | "absent" | "silent" | "read";
}
export interface Batteries { readMs: number; canAsk: boolean; devices: Battery[] }

export interface Deal {
  key: string; status: "new" | "claimed" | "dismissed"; firstSeenMs: number; title: string; store: string;
  platform: string; kind: string; url: string; image: string; price: number; normalPrice: number;
  endsMs: number | null; sources: string[];
}
export interface Feed {
  items: Deal[];
  sources: { id: string; lastSuccessMs: number | null; nextAllowedMs: number; error: string | null }[];
}

export interface ModuleSample {
  id: ModuleId; enabled: boolean; workers: number; lastPollMs: number | null; cacheBytes: number;
  queueDepth: number; childCpuPct: number; childRamBytes: number;
}
/** Ways to get frames to the encoder; the first two never leave the graphics card. */
export type Grab = "vsrcAmf" | "ddagrabAmf" | "ddagrabCopy" | "gdi";
export interface ReplayInfo { bytes: number; limitBytes: number; seconds: number; grab: Grab; zeroCopy: boolean }
/** A null limit means bursts are allowed. */
export interface Budget { cpuPct: number; ramBytes: number; workers: number; limitCpuPct: number | null; limitRamBytes: number | null }
export interface Sample {
  atMs: number; cpuPct: number; ramBytes: number; coreRamBytes: number; webviewRamBytes: number; modules: ModuleSample[];
  snapback: Budget; editor: Budget; replay: ReplayInfo | null;
}
export interface Diagnostics {
  version: string; dataDir: string; cacheDir: string; hidCompiled: boolean;
  ffmpeg: {
    ffmpeg: string; ffprobe: string | null; version: string; desktopDuplication: boolean; gpuGrabs: Grab[]; hybridMp4: boolean;
    encoders: { id: string; label: string; works: boolean }[];
  } | null;
  ffmpegError: string | null;
  storage: { label: string; path: string; freeGb: number | null }[];
}

interface Events {
  "capture://status": CaptureStatus;
  "capture://file": string;
  "capture://clip": ClipSaved;
  "export://update": Job;
  "snapback://changed": null;
  "snapback://scanning": boolean;
  "snapback://trim": TrimUpdate;
  "froobies://changed": null;
  "froobies://refreshing": boolean;
  "desk://active": string | null;
  "telemetry://sample": Sample;
  "eco://policy": Policy;
  "app://error": string;
  /** Changed from the tray. */
  "app://settings": Settings;
  /** The window is about to go away. It waits for `windowSaved`. */
  "app://closing": null;
}

export const api = {
  boot: () => invoke<{ settings: Settings; policy: Policy; view: ViewId | "" }>("app_boot"),
  windowSaved: () => invoke<void>("window_saved"),
  startupWarnings: () => invoke<string[]>("startup_warnings"),
  diagnostics: (reprobe = false) => invoke<Diagnostics>("app_diagnostics", { reprobe }),
  saveSettings: (settings: Settings) =>
    invoke<{ settings: Settings; policy: Policy; warnings: string[] }>("settings_save", { settings }),
  setActiveView: (view: ViewId) => invoke<void>("set_active_view", { view }),
  lastSample: () => invoke<Sample | null>("telemetry_last"),
  capture: {
    sources: () => invoke<CaptureSource[]>("capture_sources"),
    audioDevices: () => invoke<{ desktop: AudioEndpoint[]; mic: AudioEndpoint[] }>("capture_audio_devices"),
    preflight: (fresh: boolean) => invoke<PreflightCheck[]>("capture_preflight", { fresh }),
    installFfmpeg: () => invoke<void>("capture_install_ffmpeg"),
    status: () => invoke<CaptureStatus>("capture_status"),
    start: () => invoke<CaptureStatus>("capture_start"),
    stop: () => invoke<CaptureStatus>("capture_stop"),
    setReplay: (on: boolean) => invoke<CaptureStatus>("capture_set_replay", { on }),
    saveClip: () => invoke<string>("capture_save_clip"),
  },
  editor: {
    import: (path: string) => invoke<ImportedMedia>("editor_import", { path }),
    makeProxy: (path: string, durationMs: number) => invoke<Job>("editor_make_proxy", { path, durationMs }),
    export: (name: string, timeline: Timeline, preset: Preset) => invoke<Job>("editor_export", { name, timeline, preset }),
    jobs: () => invoke<Job[]>("editor_jobs"),
    cancel: (id: string) => invoke<Job[]>("editor_cancel_job", { id }),
    clearJobs: () => invoke<Job[]>("editor_clear_jobs"),
    /** `path`: only the path could be copied. `revealed`: nothing could, so Explorer shows the file. */
    copyExport: (id: string) => invoke<"file" | "path" | "revealed">("editor_copy_export", { id }),
    revealExport: (id: string) => invoke<void>("editor_reveal_export", { id }),
    projects: () => invoke<ProjectSummary[]>("editor_list_projects"),
    save: (id: string, name: string, timeline: Timeline) => invoke<void>("editor_save_project", { id, name, timeline }),
    load: (id: string) => invoke<Timeline>("editor_load_project", { id }),
    remove: (id: string) => invoke<void>("editor_delete_project", { id }),
  },
  snapback: {
    list: () => invoke<Clip[]>("snapback_list"),
    rescan: () => invoke<void>("snapback_rescan"),
    update: (id: number, patch: ClipPatch) => invoke<Clip>("snapback_update", { id, patch }),
    rename: (id: number, name: string) => invoke<Clip>("snapback_rename", { id, name }),
    reveal: (id: number) => invoke<void>("snapback_reveal", { id }),
    remove: (id: number) => invoke<void>("snapback_delete", { id }),
    archive: (id: number) => invoke<Clip>("snapback_archive", { id }),
    /** Returns once the work has started; `snapback://trim` reports the rest. */
    quickTrim: (id: number, inMs: number, outMs: number) => invoke<void>("snapback_quick_trim", { id, inMs, outMs }),
    thumb: (id: number) => invoke<string | null>("snapback_thumb", { id }),
    dirs: () => invoke<WatchDir[]>("snapback_dirs"),
    addDir: (path: string) => invoke<WatchDir[]>("snapback_add_dir", { path }),
    toggleDir: (id: number, enabled: boolean) => invoke<WatchDir[]>("snapback_toggle_dir", { id, enabled }),
    filters: () => invoke<SmartFilter[]>("snapback_filters"),
    saveFilters: (filters: SmartFilter[]) => invoke<void>("snapback_save_filters", { filters }),
  },
  desk: {
    battery: () => invoke<Batteries>("desk_battery"),
    devices: () => invoke<Devices>("desk_devices"),
    profiles: () => invoke<Profile[]>("desk_profiles"),
    active: () => invoke<string | null>("desk_active"),
    save: (profile: Profile) => invoke<Profile[]>("desk_save", { profile }),
    remove: (id: string) => invoke<Profile[]>("desk_delete", { id }),
    readFile: (path: string) => invoke<string>("desk_read_file", { path }),
    writeFile: (path: string, text: string) => invoke<void>("desk_write_file", { path, text }),
  },
  froobies: {
    list: () => invoke<Feed>("froobies_list"),
    refresh: () => invoke<void>("froobies_refresh"),
    setStatus: (key: string, status: Deal["status"]) => invoke<void>("froobies_set_status", { key, status }),
    open: (key: string) => invoke<void>("froobies_open", { key }),
  },
};

/** URL the webview can play or show for a local file the backend has allowed. */
export const fileUrl = (path: string) => convertFileSrc(path);

/** Subscribe for the lifetime of the component; always calls the latest handler. */
export function useEvent<K extends keyof Events>(name: K, handler: (payload: Events[K]) => void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    const off = listen<Events[K]>(name, (e) => ref.current(e.payload));
    return () => void off.then((f) => f());
  }, [name]);
}
