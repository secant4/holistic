import { Circle, LayoutGrid, Leaf, PanelBottom, PanelLeft, PanelRight, PanelTop, Search, Volume2, VolumeX } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { cx, IconButton, Knob } from "../components/glass";
import { bytes, clock } from "../lib/format";
import type { RailPlacement, ViewId } from "../lib/ipc";
import { navOf } from "../lib/look";
import { useApp, usePick } from "../lib/store";
import { useUpdates } from "../lib/updates";
import { useVersion } from "../lib/version";
import { encoderName } from "../modules/capture/encoders";
import { available, VIEWS } from "./modules";
import { WindowButtons } from "./WindowButtons";

/** One row for everything: where you are, search, the switches that apply everywhere, and the window buttons. */
export function TopBar() {
  const { view, settings } = usePick("view", "settings");
  const { layout } = settings!.appearance;
  const beside = navOf(settings!.appearance) === "left";
  const { title, searchable } = VIEWS[view];
  return (
    <header data-tauri-drag-region className={cx("relative z-10 flex h-12 shrink-0 items-center gap-3", beside ? "pl-1" : "pl-4")}>
      {layout === "focus" && view !== "home" && <IconButton label="Home (Ctrl+0)" icon={LayoutGrid} className="-ml-1" onClick={() => useApp.getState().setView("home")} />}
      <h1 data-tauri-drag-region className={cx("shrink-0 text-[15px] font-semibold", view === "home" && "sr-only")}>{title}</h1>
      <div data-tauri-drag-region className="flex h-full min-w-0 flex-1 items-center justify-center">{searchable && <SearchBox hint={searchable} />}</div>
      {layout === "focus" && <div className="text-[12px]"><CaptureState quiet /></div>}
      {view !== "home" && <Usage />}
      <Mute />
      <EcoPill />
      <WindowButtons />
    </header>
  );
}

function SearchBox({ hint }: { hint: string }) {
  const search = useApp((s) => s.search);
  return (
    <div className="relative w-full max-w-[400px]">
      <Search size={14} className="absolute top-[9px] left-3 text-faint" aria-hidden />
      <input
        id="search" type="text" className="field !pl-8" placeholder={hint} aria-label={hint} value={search} spellCheck={false}
        onChange={(e) => useApp.setState({ search: e.target.value })}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !search) return;
          e.preventDefault();
          useApp.setState({ search: "" });
        }}
      />
    </div>
  );
}

function Usage() {
  const sample = useApp((s) => s.sample);
  if (!sample) return null;
  return (
    <button type="button" title="Resource details" className="shrink-0 text-[12px] text-dim tabular-nums hover:text-ink" onClick={() => useApp.getState().openSettings("Resources")}>
      {sample.cpuPct.toFixed(1)}%<span className="mx-1.5 text-faint">·</span>{bytes(sample.ramBytes)}
    </button>
  );
}

function Mute() {
  const on = useApp((s) => s.settings!.sound.enabled);
  return <IconButton label={on ? "Mute sounds" : "Turn sounds on"} icon={on ? Volume2 : VolumeX} className={cx(!on && "text-faint")} onClick={() => useApp.getState().update((s) => void (s.sound.enabled = !on))} />;
}

function EcoPill() {
  const eco = useApp((s) => s.settings!.general.ecoMode);
  return (
    <button
      type="button" role="switch" data-tour="eco" aria-checked={eco} aria-label="Eco Mode" onClick={() => useApp.getState().update((s) => void (s.general.ecoMode = !eco))}
      title={eco ? "Eco Mode is on: no blur, less motion, slower checks" : "Eco Mode is off: full glass and motion"}
      className={cx("control !rounded-full !pr-2 !pl-2.5", eco && "text-good")}
    >
      <Leaf size={14} aria-hidden />Eco<Knob small on={eco} tone="bg-good" />
    </button>
  );
}

/** Starts loading a view as the pointer arrives, so the click feels instant. */
const ahead = (id: ViewId) => ({ onPointerEnter: () => void VIEWS[id].load(), onFocus: () => void VIEWS[id].load() });

const PANEL = { left: PanelLeft, right: PanelRight, top: PanelTop, bottom: PanelBottom };

/** Names and icons along one edge: a column at the sides, one row at the top or bottom. */
export function Rail({ at }: { at: RailPlacement }) {
  const { settings, view, setView, update } = usePick("settings", "view", "setView", "update");
  const collapsed = settings!.general.railCollapsed;
  const row = at === "top" || at === "bottom";
  const item = (id: ViewId) => {
    const { title, icon: Icon } = VIEWS[id];
    return (
      <button
        key={id} type="button" onClick={() => setView(id)} aria-current={view === id ? "page" : undefined} aria-label={title} title={collapsed ? title : undefined} {...ahead(id)}
        className={cx("press relative flex h-9 shrink-0 items-center rounded-[10px] px-[11px]", row ? "gap-2" : "gap-3", view === id ? "text-ink" : "text-dim hover:text-ink")}
      >
        <span data-on={view === id} className="fades chosen absolute inset-0 rounded-[10px]" />
        <Icon size={17} className={cx("relative shrink-0", view === id && "text-accent")} aria-hidden />
        {!collapsed && <span className="relative">{title}</span>}
      </button>
    );
  };
  return (
    <nav
      data-tauri-drag-region aria-label="Modules"
      className={cx("nav-in flex shrink-0 gap-1", row ? "h-[52px] items-center px-3" : "flex-col px-2 pt-1.5 pb-2", !row && (collapsed ? "w-[56px]" : "w-[168px]"), at === "bottom" && "border-t border-(--line)")}
    >
      {item("home")}
      {available(settings!.modules).filter((id) => id !== "settings").map(item)}
      <div data-tauri-drag-region className="flex-1" />
      {item("settings")}
      <IconButton label={collapsed ? "Show names" : "Show icons only"} icon={PANEL[at]} className="!h-9 !w-10 text-faint" onClick={() => update((s) => void (s.general.railCollapsed = !collapsed))} />
    </nav>
  );
}

export function Dock() {
  const { settings, view, setView } = usePick("settings", "view", "setView");
  return (
    <nav aria-label="Modules" className="nav-in dock flex gap-1 justify-self-center p-1.5">
      {(["home", ...available(settings!.modules)] as ViewId[]).map((id) => {
        const { title, icon: Icon } = VIEWS[id];
        return (
          <button key={id} type="button" onClick={() => setView(id)} aria-current={view === id ? "page" : undefined} aria-label={title} title={title} {...ahead(id)} className={cx("moves relative flex size-10 items-center justify-center rounded-[14px] hover:-translate-y-0.5", view === id ? "text-accent" : "text-dim hover:text-ink")}>
            <span data-on={view === id} className="fades chosen absolute inset-0 rounded-[14px]" />
            <Icon size={19} className="relative" aria-hidden />
          </button>
        );
      })}
    </nav>
  );
}

/** Renders once a second, and only while a recording is running. */
export function Elapsed({ since }: { since: number }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, []);
  return <span className="tabular-nums">{clock(Date.now() - since)}</span>;
}

/** `quiet` says nothing while nothing is going on. */
function CaptureState({ quiet }: { quiet?: boolean }) {
  const { capture, settings } = usePick("capture", "settings");
  if (!settings!.modules.capture || !capture) return null;
  const recording = capture.state === "recording";
  const text = capture.state === "failed" ? "Recording failed" : capture.state === "idle" ? "Ready" : capture.state;
  return (
    <span className="flex items-center gap-4">
      {(!quiet || capture.state !== "idle") && (
        <span className={cx("flex items-center gap-1.5", recording && "text-bad", capture.state === "failed" && "text-warn")}>
          <Circle size={8} fill="currentColor" className={cx(recording && "animate-pulse")} aria-hidden />
          {recording ? <>Recording {capture.startedMs && <Elapsed since={capture.startedMs} />}</> : text}
        </span>
      )}
      {capture.replayArmed && <span className="text-accent">Replay buffer on</span>}
      {capture.lowSpace && <span className="text-warn">Low disk space</span>}
    </span>
  );
}

function WorkState() {
  const { capture, settings, queue } = usePick("capture", "settings", "queue");
  const parts: ReactNode[] = [];
  if (settings!.modules.capture) parts.push(<span key="e">Encoder: {capture?.encoder || settings!.capture.encoder !== "auto" ? encoderName(capture?.encoder || settings!.capture.encoder) : "automatic"}</span>);
  if (settings!.modules.editor && queue > 0) parts.push(<span key="q">{queue} in the export queue</span>);
  return <span className="flex items-center justify-end gap-4">{parts}</span>;
}

/** Which Holistic this is, and what it is doing. A dock at the bottom shares the row, so it never covers the page. Focus only has the version. */
export function StatusBar() {
  const nav = useApp((s) => navOf(s.settings!.appearance));
  const update = useUpdates((s) => s.version);
  const version = (
    <span className="flex shrink-0 items-center gap-2 text-[11px] text-faint tabular-nums">
      <span>v{useVersion()}</span>
      {update && <button type="button" title={`Holistic ${update} is ready to install`} className="text-accent hover:underline" onClick={() => useApp.getState().openSettings("General")}>Update available</button>}
    </span>
  );
  if (nav === "none") return <footer className="flex h-6 shrink-0 items-center px-4">{version}</footer>;
  const left = <span className="flex min-w-0 items-center gap-3">{version}<CaptureState /></span>;
  if (nav !== "dock-bottom") return <footer className="flex h-7 shrink-0 items-center justify-between gap-4 px-4 text-[12px] text-dim">{left}<WorkState /></footer>;
  return <footer className="grid h-[72px] shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-4 px-4 pb-2 text-[12px] text-dim">{left}<Dock /><WorkState /></footer>;
}
