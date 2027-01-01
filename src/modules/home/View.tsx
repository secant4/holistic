import { ArrowLeft, ArrowRight, Compass, Eye, EyeOff, LayoutGrid, Pin, Rows3, SlidersHorizontal } from "lucide-react";
import { useState } from "react";
import { cx, GlassButton, IconButton } from "../../components/glass";
import type { AppId, CaptureStatus, Settings } from "../../lib/ipc";
import { useEscape } from "../../lib/escape";
import { usePick } from "../../lib/store";
import { available, VIEWS } from "../../shell/modules";
import { arrange, move, toggle } from "./tiles";

const ABOUT: Record<AppId, string> = {
  snapback: "Your clips, sorted by game",
  editor: "Cut, arrange and export for Discord",
  capture: "Record, and keep the last seconds ready",
  deskctrl: "Mouse and keyboard, battery and profiles",
  froobies: "Free games and good deals",
  settings: "Look, sound, hotkeys and storage",
};

const live = (id: AppId, c: CaptureStatus | null) =>
  id !== "capture" || !c ? null : c.state === "recording" ? <span className="text-bad">Recording</span> : c.replayArmed ? <span className="text-accent">Replay on</span> : null;

export default function HomeView() {
  const { settings, capture, setView, update, startTour } = usePick("settings", "capture", "setView", "update", "startTour");
  const [editing, setEditing] = useState(false);
  useEscape(() => setEditing(false), editing);
  const { home, modules } = settings!;
  const all = available(modules);
  const { pinned, rest, hidden } = arrange(home, all);
  const change = (next: Partial<Settings["home"]>) => update((s) => void Object.assign(s.home, next));

  const tile = (id: AppId) => {
    const { title, icon: Icon, load } = VIEWS[id];
    const group = pinned.includes(id) ? pinned : rest;
    const at = group.indexOf(id);
    const isHidden = at < 0;
    const state = live(id, capture);
    return (
      <li key={id} className={cx("glass press relative flex", home.compact ? "min-h-[56px]" : "min-h-[148px] flex-col", isHidden && "opacity-50")}>
        <button
          type="button" disabled={editing} onClick={() => setView(id)} onPointerEnter={() => void load()} onFocus={() => void load()}
          className={cx("flex flex-1 rounded-[15px] text-left", !editing && "hover:bg-(--hover)", home.compact ? "items-center gap-4 px-4" : "flex-col justify-between p-5")}
        >
          <Icon size={home.compact ? 18 : 22} strokeWidth={1.6} className={cx(pinned.includes(id) ? "text-accent" : "text-dim")} aria-hidden />
          <span className={cx(home.compact && "flex flex-1 items-baseline gap-3")}>
            <span className={cx("block font-display font-semibold tracking-tight", home.compact ? "text-[14px]" : "text-[19px] leading-tight")}>{title}</span>
            <span className="label mt-1 block">{ABOUT[id]}</span>
          </span>
          {state && <span className={cx("text-[12px]", !home.compact && "absolute top-5 right-5")}>{state}</span>}
        </button>
        {editing && (
          <div className={cx("flex items-center", home.compact ? "pr-3" : "absolute top-3 right-3")}>
            {!isHidden && <IconButton label={`Move ${title} back`} icon={ArrowLeft} disabled={at === 0} onClick={() => change(move(home, all, id, -1))} />}
            {!isHidden && <IconButton label={`Move ${title} forward`} icon={ArrowRight} disabled={at === group.length - 1} onClick={() => change(move(home, all, id, 1))} />}
            {!isHidden && <IconButton label={pinned.includes(id) ? `Unpin ${title}` : `Pin ${title}`} icon={Pin} active={pinned.includes(id)} onClick={() => change({ pinned: toggle(home.pinned, id) })} />}
            {id !== "settings" && <IconButton label={isHidden ? `Show ${title}` : `Hide ${title}`} icon={isHidden ? Eye : EyeOff} onClick={() => change({ hidden: toggle(home.hidden, id) })} />}
          </div>
        )}
      </li>
    );
  };

  return (
    <div className="mx-auto flex min-h-full w-full max-w-[860px] flex-col justify-center gap-4 px-4 py-6">
      <ul aria-label="Modules" data-tour="tiles" className={cx("grid gap-3", home.compact ? "grid-cols-1" : "grid-cols-2 md:grid-cols-3")}>
        {[...pinned, ...rest, ...(editing ? hidden : [])].map(tile)}
      </ul>
      <div className="flex items-center justify-end gap-1">
        {!editing && <GlassButton variant="ghost" icon={Compass} className={home.tourSeen ? "text-faint" : "text-accent"} onClick={startTour}>Take the tour</GlassButton>}
        {editing && <IconButton label={home.compact ? "Show as cards" : "Show as a compact list"} icon={home.compact ? LayoutGrid : Rows3} onClick={() => change({ compact: !home.compact })} />}
        <GlassButton variant={editing ? "primary" : "ghost"} icon={editing ? undefined : SlidersHorizontal} className={cx(!editing && "text-faint")} onClick={() => setEditing(!editing)}>{editing ? "Done" : "Customize"}</GlassButton>
      </div>
    </div>
  );
}
