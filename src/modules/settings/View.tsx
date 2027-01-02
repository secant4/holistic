import { open } from "@tauri-apps/plugin-dialog";
import { ArrowUpRight, Bug, Compass, FolderOpen, Play, SearchX } from "lucide-react";
import { lazy, Suspense, useEffect, useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import { previewSound } from "../../audio";
import { cx, Empty, Field, GlassBadge, GlassButton, GlassPanel, GlassToggle, Highlight, IconButton, Marked, Segmented, Slider, TextField } from "../../components/glass";
import { api, type Diagnostics, type ModuleId, type Settings } from "../../lib/ipc";
import { attempt, useApp, usePick } from "../../lib/store";
import { VIEWS } from "../../shell/modules";
import { find, panels, TABS, type Entry, type Tab } from "./entries";
import { TRANSLUCENT } from "../../lib/look";
import { Crashes } from "./Crashes";
import { AccentPicker, GlassOpacity, LayoutPicker, ThemePicker } from "./Look";
import { Updates } from "./Updates";
import { Budgets, copyReport, EcoTable, GRABS, Usage } from "./Resources";

const ReportIssue = lazy(() => import("./ReportIssue").then((m) => ({ default: m.ReportIssue })));

interface Ctx { s: Settings; set: (change: (s: Settings) => void) => void; diag?: Diagnostics; load: (reprobe?: boolean) => Promise<void>; report: () => void }
interface Item extends Entry {
  render: (c: Ctx) => ReactNode;
  /** Left out of its tab otherwise. The search still finds it, and it then says what it needs. */ when?: (s: Settings) => boolean;
  /** Draws its own panels. */ bare?: boolean;
  /** Takes a full row where the panel has two columns. */ wide?: boolean;
}

/** An on/off setting. */
const toggle = (e: Omit<Item, "render">, get: (s: Settings) => boolean, set: (s: Settings, v: boolean) => void, disabled?: (s: Settings) => boolean): Item => ({
  ...e, render: (c) => <GlassToggle label={e.label} hint={e.hint} checked={get(c.s)} disabled={disabled?.(c.s)} onChange={(v) => c.set((s) => set(s, v))} />,
});
const moduleToggle = (id: ModuleId, hint: string): Item =>
  toggle({ id: `module-${id}`, tab: "General", group: "Modules", label: VIEWS[id].title, hint, keywords: "module turn off disable enable" }, (s) => s.modules[id], (s, v) => void (s.modules[id] = v));
const offerToggle = (id: "gamerpower" | "epic" | "cheapshark", label: string): Item =>
  toggle({ id: `offers-${id}`, tab: "General", group: "Offer sources", label, keywords: "froobies free games deals source" }, (s) => s.froobies[id], (s, v) => void (s.froobies[id] = v));

const pathRow = (key: Exclude<keyof Settings["paths"], "ffmpeg" | "minFreeGb">, label: string, hint = ""): Item => ({
  id: `path-${key}`, tab: "Storage", group: "Folders", label, hint, keywords: "path folder location drive disk",
  render: ({ s, set, diag }) => {
    const free = diag?.storage.find((d) => d.path === s.paths[key])?.freeGb;
    const pick = (v: string) => set((x) => void (x.paths[key] = v.trim()));
    return (
      <Field label={label} hint={[free != null && `${free.toFixed(0)} GB free.`, hint].filter(Boolean).join(" ")}>
        <span className="flex gap-2">
          <TextField value={s.paths[key]} placeholder="Not set" onCommit={pick} />
          <IconButton label={`Choose ${label.toLowerCase()} folder`} icon={FolderOpen} onClick={async (e) => { e.preventDefault(); const p = await open({ directory: true }); if (p) pick(p); }} />
        </span>
      </Field>
    );
  },
});

/** Press the combination itself. Backspace clears it, Escape cancels. */
function HotkeyField({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  const [listening, setListening] = useState(false);
  const onKey = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (!listening || e.key === "Tab") return;
    e.preventDefault();
    e.stopPropagation();
    if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return;
    setListening(false);
    if (e.key === "Escape") return;
    if (e.key === "Backspace") return onChange("");
    const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
    const isF = /^F\d+$/.test(e.code);
    // A bare letter as a global hotkey would swallow that key everywhere.
    if (!mods.length && !isF) return useApp.getState().toast("Use Ctrl, Alt or Shift with that key, or an F key", "error");
    onChange([...mods, e.code.replace(/^(Key|Digit)/, "")].join("+"));
  };
  return (
    <div className="flex items-center justify-between py-1.5">
      <span><Marked>{label}</Marked></span>
      <button type="button" aria-label={`${label} hotkey, ${value || "none"}`} onClick={() => setListening(true)} onBlur={() => setListening(false)} onKeyDown={onKey} className={cx("control min-w-44", listening && "!border-accent text-accent")}>
        {listening ? "Press keys" : value || "None"}
      </button>
    </div>
  );
}

const ITEMS: Item[] = [
  { id: "theme", tab: "Appearance", group: "Appearance", label: "Theme", keywords: "liquid glass midnight aurora obsidian matte frosted slate nordic daylight warm parchment paper oled stealth high contrast accessibility dark light black white color look preset", render: () => <ThemePicker /> },
  { id: "accent", tab: "Appearance", group: "Appearance", label: "Accent color", keywords: "swatch colour highlight tint", render: () => <div><span className="label mb-2 block"><Marked>Accent color</Marked></span><AccentPicker /></div> },
  toggle({ id: "transparency", tab: "Appearance", group: "Appearance", label: "Translucent window", hint: "Lets Windows blend the desktop in. Opaque themes and Eco Mode go without.", keywords: "mica acrylic blur glass transparency" }, (s) => s.general.transparency, (s, v) => void (s.general.transparency = v), (s) => s.general.ecoMode || !TRANSLUCENT.includes(s.appearance.theme)),
  { id: "glass-opacity", tab: "Appearance", group: "Appearance", label: "Liquid Glass opacity", hint: "Lower lets more of the desktop through.", keywords: "transparency translucent see-through percent tint alpha slider window background wallpaper", when: (s) => TRANSLUCENT.includes(s.appearance.theme), render: () => <GlassOpacity label="Liquid Glass opacity" /> },
  { id: "layout", tab: "Appearance", group: "Layout", label: "Layout", keywords: "rail canvas sidebar compact dock pill focus minimal navigation position placement left right top bottom bar side move", render: () => <LayoutPicker /> },
  toggle({ id: "home-compact", tab: "Appearance", group: "Layout", label: "Compact start screen", hint: "A list instead of cards. Customize on the start screen picks, pins and orders the tiles.", keywords: "home homescreen launcher tiles" }, (s) => s.home.compact, (s, v) => void (s.home.compact = v)),
  {
    id: "intro", tab: "Appearance", group: "Opening", label: "Opening animation", hint: "Writes the name when Holistic starts. Any click or key skips it.", keywords: "intro splash hello cursive boot replay",
    render: ({ s, set }) => (
      <div className="flex items-center gap-4">
        <div className="flex-1"><GlassToggle label="Opening animation" hint="Writes the name when Holistic starts. Any click or key skips it." checked={s.appearance.intro} onChange={(v) => set((x) => void (x.appearance.intro = v))} /></div>
        <GlassButton icon={Play} onClick={() => useApp.setState((a) => ({ intro: a.intro + 1 }))}>Replay</GlassButton>
      </div>
    ),
  },

  toggle({ id: "sound", tab: "Sound", group: "Sound", label: "Sounds", hint: "All sounds below. The speaker at the top does the same.", keywords: "audio mute master quiet silence" }, (s) => s.sound.enabled, (s, v) => void (s.sound.enabled = v)),
  { id: "volume", tab: "Sound", group: "Sound", label: "Volume", keywords: "audio loud sound level", render: ({ s, set }) => <Slider label="Volume" value={s.sound.volume} min={0} max={100} step={5} format={(v) => `${v}%`} onCommit={(v) => set((x) => void (x.sound.volume = v))} /> },
  toggle({ id: "clicks", tab: "Sound", group: "In this window", label: "Mouse clicks", hint: "On buttons, tabs and cards. Silent while you record, so they stay out of the video.", keywords: "click sound tactile" }, (s) => s.sound.clicks, (s, v) => void (s.sound.clicks = v)),
  toggle({ id: "typing", tab: "Sound", group: "In this window", label: "Keyboard", hint: "While you type in search and other text boxes", keywords: "typing keys creamy thock mechanical" }, (s) => s.sound.typing, (s, v) => void (s.sound.typing = v)),
  {
    id: "profile", tab: "Sound", group: "In this window", label: "Keyboard sound", keywords: "creamy pom soft tactile muted switch profile preset thock marbly",
    render: ({ s, set }) => (
      <div>
        <span className="label mb-1 block"><Marked>Keyboard sound</Marked></span>
        <div className="flex items-center gap-2">
          <Segmented label="Keyboard sound" value={s.sound.profile} onChange={(v) => { set((x) => void (x.sound.profile = v)); setTimeout(previewSound, 60); }} options={[{ value: "pom", label: "Creamy POM" }, { value: "tactile", label: "Soft Tactile" }, { value: "muted", label: "Muted" }]} />
          <IconButton label="Play a sample" icon={Play} disabled={!s.sound.enabled} onClick={previewSound} />
        </div>
      </div>
    ),
  },
  toggle({ id: "chime", tab: "Sound", group: "Clips", label: "Chime when a clip is saved", hint: "Also plays in games, without the window. A recording of the desktop sound picks it up.", keywords: "snapback medal confirmation notification sound" }, (s) => s.sound.chime, (s, v) => void (s.sound.chime = v)),

  { id: "updates", tab: "General", group: "Updates", label: "Check for updates", keywords: "update upgrade new version release download install restart github about", render: () => <Updates /> },
  toggle({ id: "check-updates", tab: "General", group: "Updates", label: "Check for updates on startup", hint: "One small request to GitHub each time Holistic starts, none after that. Skipped in Eco Mode.", keywords: "automatic auto update version internet" }, (s) => s.general.checkUpdates, (s, v) => void (s.general.checkUpdates = v)),
  toggle({ id: "start-with-windows", tab: "General", group: "Startup", label: "Start with Windows", hint: "Opens in the tray when you sign in, without a window. Windows lists it under Settings > Apps > Startup.", keywords: "autostart boot login sign in launch automatic tray" }, (s) => s.general.startWithWindows, (s, v) => void (s.general.startWithWindows = v)),
  toggle({ id: "replay-on-start", tab: "General", group: "Startup", label: "Turn on the replay buffer at start", hint: "Each time Holistic starts, with the screen, sound and microphone chosen in Capture. It stays in memory until you save a clip.", keywords: "snapback replay instant clip automatic autostart arm boot capture" }, (s) => s.capture.replayOnStart, (s, v) => void (s.capture.replayOnStart = v), (s) => !s.modules.capture),
  moduleToggle("snapback", "Clip library and folder watching"),
  moduleToggle("editor", "Timeline, proxies and exports"),
  moduleToggle("capture", "Recording, replay buffer and global hotkeys"),
  moduleToggle("deskctrl", "Mouse and keyboard battery and profiles"),
  moduleToggle("froobies", "Free games and deals"),
  toggle({ id: "tray", tab: "General", group: "Tray", label: "Keep running in the tray when closed", hint: "The replay buffer, recordings, exports and hotkeys carry on. Quit from the tray icon.", keywords: "close minimize background quit" }, (s) => s.general.closeToTray, (s, v) => void (s.general.closeToTray = v)),
  toggle({ id: "free-window", tab: "General", group: "Tray", label: "Free the window while you play", hint: "During a capture, a window that is minimized or behind a fullscreen game for 10 seconds closes to the tray.", keywords: "memory ram game headless" }, (s) => s.general.freeWindowInGame, (s, v) => void (s.general.freeWindowInGame = v)),
  toggle({ id: "ask-battery", tab: "General", group: "DeskCtrl", label: "Ask mice and keyboards directly", hint: "For battery and settings of known models, when you open DeskCtrl or read again. Pauses in Eco Mode and while a game runs. A change is only made after you confirm it.", keywords: "mouse keyboard battery hid usb razer logitech wooting sora aula dpi polling telemetry" }, (s) => s.deskctrl.askBattery, (s, v) => void (s.deskctrl.askBattery = v)),
  toggle({ id: "open-rgb", tab: "General", group: "DeskCtrl", label: "Use OpenRGB for colors", hint: "Needs OpenRGB with its SDK server running on this PC. DeskCtrl can then give your devices the color of a profile. Nothing leaves the PC.", keywords: "rgb light color lighting openrgb" }, (s) => s.deskctrl.openRgb, (s, v) => void (s.deskctrl.openRgb = v)),
  {
    id: "tour", tab: "General", group: "About & Support", label: "Guided tour", hint: "Home, Eco Mode, clips, Discord export and DeskCtrl in about a minute.", keywords: "tutorial onboarding help guide walkthrough introduction learn start",
    render: () => (
      <div className="flex items-center justify-between gap-4">
        <span><Marked>Guided tour</Marked><span className="label block"><Marked>Home, Eco Mode, clips, Discord export and DeskCtrl in about a minute.</Marked></span></span>
        <GlassButton icon={Compass} onClick={() => useApp.getState().startTour()}>Start</GlassButton>
      </div>
    ),
  },
  {
    id: "report", tab: "General", group: "About & Support", label: "Report an issue", hint: "A bug or an idea. Opens a filled-in form on GitHub, and you see everything before it is sent.", keywords: "bug feedback feature request idea problem broken contact support github diagnostics",
    render: ({ report }) => (
      <div className="flex items-center justify-between gap-4">
        <span><Marked>Report an issue</Marked><span className="label block"><Marked>A bug or an idea. Opens a filled-in form on GitHub, and you see everything before it is sent.</Marked></span></span>
        <GlassButton icon={Bug} className="shrink-0" onClick={report}>Report an Issue</GlassButton>
      </div>
    ),
  },
  offerToggle("gamerpower", "GamerPower"), offerToggle("epic", "Epic Games"), offerToggle("cheapshark", "CheapShark"),

  {
    id: "capture", tab: "Capture", group: "Recording and replay", label: "Recording and replay options", hint: "Source, resolution, encoder, bitrate, audio tracks and replay length are in Capture.", keywords: "fps frame rate quality cqp microphone mic desktop audio buffer seconds memory limit pointer hevc h264 amf nvenc nvidia amd display window",
    render: () => (
      <div className="flex items-center justify-between gap-4">
        <span><Marked>Recording and replay options</Marked><span className="label block"><Marked>Source, resolution, encoder, bitrate, audio tracks and replay length are in Capture.</Marked></span></span>
        <GlassButton icon={ArrowUpRight} onClick={() => useApp.getState().setView("capture")}>Open Capture</GlassButton>
      </div>
    ),
  },
  toggle({ id: "banner", tab: "Capture", group: "Recording and replay", label: "Show “Clipped 30s” over games", hint: "For borderless and windowed games. A game in exclusive fullscreen hides it. Never part of the video.", keywords: "toast banner notification overlay snapback message" }, (s) => s.capture.clipBanner, (s, v) => void (s.capture.clipBanner = v)),
  {
    id: "ffmpeg", tab: "Capture", group: "FFmpeg", label: "Location", hint: "Leave empty to use bin\\ffmpeg.exe next to Holistic, then PATH.", keywords: "ffmpeg path exe",
    render: ({ s, set }) => (
      <Field label="Location" hint="Leave empty to use bin\ffmpeg.exe next to Holistic, then PATH.">
        <span className="flex gap-2">
          <TextField value={s.paths.ffmpeg} placeholder="Automatic" onCommit={(v) => set((x) => void (x.paths.ffmpeg = v.trim()))} />
          <IconButton label="Choose ffmpeg.exe" icon={FolderOpen} onClick={async (e) => { e.preventDefault(); const p = await open({ filters: [{ name: "FFmpeg", extensions: ["exe"] }] }); if (p) set((x) => void (x.paths.ffmpeg = p)); }} />
        </span>
      </Field>
    ),
  },
  {
    id: "encoders", tab: "Capture", group: "FFmpeg", label: "Encoders", keywords: "amd amf nvidia nvenc geforce rtx gtx h264 hevc x264 test hardware gpu",
    render: ({ diag, load }) => (
      <div>
        <div className="mb-2 flex items-center justify-between"><span className="label"><Marked>Encoders</Marked></span><GlassButton onClick={() => load(true)}>Test again</GlassButton></div>
        <div className="grid gap-2">
          {diag?.ffmpegError && <p className="text-warn">{diag.ffmpegError}. Capture can install it for you.</p>}
          {diag?.ffmpeg?.encoders.map((e, i, all) => <div key={e.id} className="flex items-center justify-between gap-4"><span>{e.label}{e.problem && all.findIndex((x) => x.problem === e.problem) === i && <span className="label block text-warn">{e.problem}</span>}</span><GlassBadge tone={e.works ? "good" : "neutral"}>{e.works ? "Working" : "Not working here"}</GlassBadge></div>)}
        </div>
      </div>
    ),
  },

  pathRow("recordings", "Raw recordings"), pathRow("clips", "Instant clips"), pathRow("exports", "Exports"),
  pathRow("proxies", "Proxies", "Small preview copies. Best on a fast drive."), pathRow("archive", "Archive", "Where Snapback moves clips you archive."),
  { id: "min-free", tab: "Storage", group: "Folders", label: "Warn below", keywords: "free space disk full low gb", render: ({ s, set }) => <Slider label="Warn below" value={s.paths.minFreeGb} min={2} max={200} format={(v) => `${v} GB free`} onCommit={(v) => set((x) => void (x.paths.minFreeGb = v))} /> },

  { id: "key-record", tab: "Hotkeys", group: "Everywhere", label: "Start or stop recording", keywords: "hotkey keybind shortcut global", render: ({ s, set }) => <HotkeyField label="Start or stop recording" value={s.hotkeys.record} onChange={(v) => set((x) => void (x.hotkeys.record = v))} /> },
  { id: "key-clip", tab: "Hotkeys", group: "Everywhere", label: "Save instant clip", keywords: "hotkey keybind shortcut global replay", render: ({ s, set }) => <HotkeyField label="Save instant clip" value={s.hotkeys.clip} onChange={(v) => set((x) => void (x.hotkeys.clip = v))} /> },
  { id: "key-help", tab: "Hotkeys", group: "Everywhere", label: "How to change a hotkey", hint: "These work in every app while Capture is on. Click one and press the new keys; Backspace removes it.", render: () => <p className="label">These work in every app while Capture is on. Click one and press the new keys; Backspace removes it.</p> },
  {
    id: "key-window", tab: "Hotkeys", group: "In this window", label: "Window shortcuts", keywords: "keyboard ctrl home module search fullscreen f11",
    render: () => <dl className="grid grid-cols-[120px_1fr] gap-y-2">{[["Ctrl+0", "Home"], ["Ctrl+1 to 6", "Modules, in the order of the navigation"], ["Ctrl+F", "Search, where there is one"], ["F11", "Full screen"], ["Esc", "Close what is open, then leave full screen"]].map(([k, v]) => <div key={k} className="contents"><dt className="text-dim">{k}</dt><dd>{v}</dd></div>)}</dl>,
  },

  { id: "budgets", tab: "Resources", group: "Budgets", label: "Resource budgets", keywords: "cpu ram memory snapback editor limit usage performance", bare: true, render: () => <Budgets /> },
  toggle({ id: "eco", tab: "Resources", group: "Eco Mode", label: "Eco Mode", hint: "Trades polish and background work for lower CPU and GPU use. Also at the top and in the tray menu.", keywords: "power save performance blur animation" }, (s) => s.general.ecoMode, (s, v) => void (s.general.ecoMode = v)),
  { id: "eco-table", tab: "Resources", group: "Eco Mode", label: "What Eco Mode changes", render: () => <EcoTable /> },
  { id: "poll", tab: "Resources", group: "Limits", label: "Check offers every", keywords: "froobies poll interval minutes", render: ({ s, set }) => <Slider label="Check offers every" value={s.froobies.pollMinutes} min={5} max={240} step={5} format={(v) => `${v} min`} onCommit={(v) => set((x) => void (x.froobies.pollMinutes = v))} /> },
  {
    id: "eco-poll", tab: "Resources", group: "Limits", label: "In Eco Mode, check offers", keywords: "froobies poll interval",
    render: ({ s, set }) => <div><span className="label mb-1 block"><Marked>In Eco Mode, check offers</Marked></span><Segmented label="Eco interval" value={s.froobies.ecoPollMinutes} onChange={(v) => set((x) => void (x.froobies.ecoPollMinutes = v))} options={[{ value: 60, label: "60 min" }, { value: 240, label: "4 h" }, { value: 0, label: "Only by hand" }]} /></div>,
  },
  { id: "exports", tab: "Resources", group: "Limits", label: "Exports at once", keywords: "editor workers parallel queue", render: ({ s, set }) => <Slider label="Exports at once" value={s.resources.maxExportWorkers} min={1} max={4} format={String} onCommit={(v) => set((x) => void (x.resources.maxExportWorkers = v))} /> },
  { id: "sampling", tab: "Resources", group: "Limits", label: "Measure resources every", keywords: "telemetry sample seconds", render: ({ s, set }) => <Slider label="Measure resources every" value={s.resources.sampleSeconds} min={1} max={30} format={(v) => `${v} s`} onCommit={(v) => set((x) => void (x.resources.sampleSeconds = v))} /> },
  { ...toggle({ id: "only-open", tab: "Resources", group: "Limits", label: "Check offers only while Froobies is open", keywords: "background poll" }, (s) => s.froobies.onlyWhenOpen, (s, v) => void (s.froobies.onlyWhenOpen = v)), wide: true },
  { id: "usage", tab: "Resources", group: "Everything", label: "Usage by module", keywords: "cpu ram memory workers cache queue telemetry webview", render: () => <Usage /> },

  {
    id: "crashes", tab: "Diagnostics", group: "Crashes", label: "Crashes", hint: "Crashes of Holistic, and crashes of the PC and its graphics driver in the last 30 days.",
    keywords: "crash blue screen bsod freeze restart power driver timeout tdr why reason report github norton antivirus", render: () => <Crashes />,
  },
  {
    id: "diagnostics", tab: "Diagnostics", group: "Diagnostics", label: "Versions and folders", keywords: "about version data cache ffmpeg ffprobe report hid",
    render: ({ diag, load }) => {
      const rows = diag && [
        ["Version", diag.version], ["Data", diag.dataDir], ["Cache", diag.cacheDir],
        ["FFmpeg", diag.ffmpeg ? `${diag.ffmpeg.version}, ${diag.ffmpeg.ffmpeg}` : diag.ffmpegError!],
        ["ffprobe", diag.ffmpeg?.ffprobe ?? "Not found"], ["Display capture", diag.ffmpeg?.desktopDuplication ? (diag.ffmpeg.gpuGrabs.length ? `Stays on the GPU: ${diag.ffmpeg.gpuGrabs.map((g) => GRABS[g]).join(", ")}` : "Available, copied through memory") : "Not available"],
        ["Crash-safe recordings", diag.ffmpeg?.hybridMp4 ? "Yes" : "Needs FFmpeg 7.1 or newer"], ["USB device adapter", diag.hidCompiled ? "Included" : "Not in this build"],
      ];
      return !rows ? <p className="label">Checking.</p> : (
        <div>
          <dl className="grid grid-cols-[170px_1fr] gap-y-2">{rows.map(([k, v]) => <div key={k} className="contents"><dt className="text-dim">{k}</dt><dd className="break-all select-text">{v}</dd></div>)}</dl>
          <div className="mt-5 flex gap-2"><GlassButton onClick={copyReport}>Copy diagnostics</GlassButton><GlassButton onClick={() => load(true)}>Check again</GlassButton></div>
        </div>
      );
    },
  },
];
const TWO_COLUMNS = ["Limits"];

export default function SettingsView() {
  const { settings, update, search, tab } = usePick("settings", "update", "search", "tab");
  const [diag, setDiag] = useState<Diagnostics>();
  const [target, setTarget] = useState<string>();
  const [reporting, setReporting] = useState(false);
  const load = (reprobe = false) => attempt(api.diagnostics(reprobe)).then(setDiag);
  useEffect(() => void load(), [settings!.paths]);
  const query = search.trim();
  const shown = useMemo(() => panels(query ? find(ITEMS, query) : ITEMS.filter((e) => e.tab === tab && (e.when?.(settings!) ?? true))), [query, tab, settings!.appearance.theme]);
  // Arriving from a search result: bring the control into view and point at it once.
  useEffect(() => {
    if (!target) return;
    document.querySelector(`[data-setting="${target}"]`)?.scrollIntoView({ block: "center" });
    const timer = setTimeout(() => setTarget(undefined), 1600);
    return () => clearTimeout(timer);
  }, [target]);
  const jump = (to: Tab, id: string) => {
    useApp.setState({ search: "", tab: to });
    setTarget(id);
  };
  const ctx: Ctx = { s: settings!, set: update, diag, load, report: () => setReporting(true) };

  return (
    <div className="mx-auto grid max-w-[880px] gap-3">
      <div className={cx(query && "opacity-45")}><Segmented label="Settings section" value={tab} onChange={(t) => useApp.setState({ tab: t, search: "" })} options={TABS.map((t) => ({ value: t, label: t }))} /></div>
      <Highlight value={query}>
        {shown.map((p) => {
          const items = p.items.map((e) => (
            <div key={e.id} data-setting={e.id} className={cx("relative", e.wide && "md:col-span-2")}>
              {target === e.id && <span aria-hidden className="pointed absolute -inset-2 rounded-[12px] border border-accent" />}
              {e.render(ctx)}
            </div>
          ));
          if (p.items.every((e) => e.bare)) return <div key={p.key}>{items}</div>;
          return (
            <GlassPanel
              key={p.key} title={p.group}
              actions={query && <GlassButton variant="ghost" icon={ArrowUpRight} className="text-dim" onClick={() => jump(p.tab, p.items[0]!.id)}>{p.tab}</GlassButton>}
            >
              <div className={cx("grid gap-4", TWO_COLUMNS.includes(p.group) && "md:grid-cols-2")}>{items}</div>
            </GlassPanel>
          );
        })}
      </Highlight>
      {query && !shown.length && <div className="h-64"><Empty icon={SearchX} title={`Nothing found for “${query}”`}>Try another word, such as sound, folder or hotkey.</Empty></div>}
      {!query && tab !== "General" && <button type="button" className="label justify-self-end px-1 hover:text-ink hover:underline" onClick={ctx.report}>Report an issue</button>}
      {reporting && <Suspense fallback={null}><ReportIssue onClose={() => setReporting(false)} /></Suspense>}
    </div>
  );
}
