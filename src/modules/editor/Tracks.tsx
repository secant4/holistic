import { Lock, LockOpen, Volume2, VolumeX } from "lucide-react";
import { useRef, useState, type PointerEvent as Ptr } from "react";
import { cx } from "../../components/glass";
import { clock, fileName } from "../../lib/format";
import { seek, useEditor, usePlay } from "./store";
import { applyEdit, durationMs, endMs, linkedIds, snap, snapMove, snapPoints, type Edit, type TimelineClip } from "./timeline";

const HEAD = 132;
const ROW = 44;
const STEPS = [100, 250, 500, 1000, 2000, 5000, 10_000, 30_000, 60_000, 300_000, 600_000];

function Playhead({ scale }: { scale: number }) {
  const ms = usePlay((s) => s.ms);
  return <div className="pointer-events-none absolute inset-y-0 z-20 w-px bg-accent" style={{ transform: `translateX(${HEAD + ms * scale}px)` }}><div className="-ml-[4px] size-[9px] rounded-b-full bg-accent" /></div>;
}

/** `scale` is pixels per millisecond. */
export function Tracks({ scale, snapping }: { scale: number; snapping: boolean }) {
  const { history, selected, edit } = useEditor();
  // While dragging, edits apply to a draft; only the drop enters the undo history.
  const [draft, setDraft] = useState<Edit | null>(null);
  const lanes = useRef<HTMLDivElement>(null);
  const base = history.present;
  const t = draft ? applyEdit(base, draft) : base;
  const length = Math.max(durationMs(t) + 10_000, 30_000);
  const step = STEPS.find((s) => s * scale >= 76) ?? 600_000;
  const threshold = snapping ? 8 / scale : 0;

  const scrub = (e: Ptr) => {
    if (e.button !== 0) return;
    const box = e.currentTarget.getBoundingClientRect();
    const to = (x: number) => {
      const ms = (x - box.left) / scale;
      seek(snapping ? snap(ms, snapPoints(base, -1, new Set()).filter((p) => p >= 0), threshold) : ms);
    };
    usePlay.setState({ playing: false });
    drag(e, (m) => to(m.clientX));
    to(e.clientX);
  };

  const drag = (e: Ptr, onMove: (m: PointerEvent) => void, onEnd?: (cancelled: boolean) => void) => {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const end = (x: PointerEvent) => {
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
      onEnd?.(x.type === "pointercancel");
    };
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  };

  const grab = (e: Ptr, c: TimelineClip, mode: "move" | "trimStart" | "trimEnd") => {
    if (e.button !== 0) return;
    e.stopPropagation();
    useEditor.setState({ selected: c.id });
    const points = snapPoints(base, usePlay.getState().ms, linkedIds(base, c.id));
    const x0 = e.clientX;
    let pending: Edit | null = null;
    drag(e, (m) => {
      const d = (m.clientX - x0) / scale;
      if (!pending && Math.abs(m.clientX - x0) < 4 && mode === "move") return;
      if (mode === "move") {
        const start = Math.round(c.timelineStartMs + d);
        const row = Math.floor((m.clientY - lanes.current!.getBoundingClientRect().top) / ROW);
        const to = threshold ? snapMove(start, endMs(c) - c.timelineStartMs, points, threshold) : start;
        pending = { type: "move", id: c.id, to: Math.round(to), trackId: base.tracks[row]?.id };
      } else {
        const edge = (mode === "trimStart" ? c.timelineStartMs : endMs(c)) + d;
        pending = { type: mode, id: c.id, to: Math.round(threshold ? snap(edge, points, threshold) : edge) };
      }
      setDraft(pending);
    }, (cancelled) => {
      if (pending && !cancelled) edit(pending);
      setDraft(null);
    });
  };

  const flag = "flex size-6 items-center justify-center rounded-md hover:bg-(--hover)";
  return (
    <div className="glass relative overflow-auto" tabIndex={-1}>
      <div className="relative" style={{ width: HEAD + length * scale }}>
        <Playhead scale={scale} />
        <div className="h-6 border-b border-(--hairline) text-[11px] text-faint" style={{ paddingLeft: HEAD }}>
          <div className="relative h-full" onPointerDown={scrub}>
            {Array.from({ length: Math.ceil(length / step) }, (_, i) => (
              <span key={i} className="pointer-events-none absolute top-1 border-l border-(--hairline) pl-1 tabular-nums" style={{ left: i * step * scale }}>
                {clock(i * step)}{step < 1000 && `.${String((i * step) % 1000).padStart(3, "0").slice(0, 2)}`}
              </span>
            ))}
          </div>
        </div>
        <div ref={lanes}>
          {t.tracks.map((k) => (
            <div key={k.id} className="relative border-b border-(--line)" style={{ height: ROW }}>
              <div className="sticky left-0 z-10 flex h-full items-center border-r border-(--hairline) bg-(--solid-1) pr-1 pl-3" style={{ width: HEAD }}>
                <span className="flex-1 truncate text-[12px] text-dim">{k.name}</span>
                <button type="button" aria-label={`${k.muted ? "Unmute" : "Mute"} ${k.name}`} className={cx(flag, k.muted ? "text-warn" : "text-faint")} onClick={() => edit({ type: "patchTrack", id: k.id, patch: { muted: !k.muted } })}>{k.muted ? <VolumeX size={13} /> : <Volume2 size={13} />}</button>
                <button type="button" aria-label={`${k.locked ? "Unlock" : "Lock"} ${k.name}`} className={cx(flag, k.locked ? "text-warn" : "text-faint")} onClick={() => edit({ type: "patchTrack", id: k.id, patch: { locked: !k.locked } })}>{k.locked ? <Lock size={13} /> : <LockOpen size={13} />}</button>
              </div>
              <div className="absolute inset-y-0 right-0" style={{ left: HEAD }} onPointerDown={(e) => { useEditor.setState({ selected: null }); scrub(e); }}>
                {t.clips.filter((c) => c.trackId === k.id).map((c) => (
                  <div
                    key={c.id} onPointerDown={(e) => grab(e, c, "move")}
                    className={cx(
                      "absolute inset-y-[3px] overflow-hidden rounded-[8px] border px-2.5 text-[11px] leading-[36px] whitespace-nowrap",
                      "text-white", k.kind === "video" ? "border-[#5f8fd6]/60 bg-[#2b4672]" : "border-[#4fa183]/60 bg-[#214f42]",
                      c.id === selected && "!border-accent ring-2 ring-accent", (c.muted || k.muted) && "opacity-45",
                    )}
                    style={{ left: c.timelineStartMs * scale, width: Math.max(3, (endMs(c) - c.timelineStartMs) * scale) }}
                  >
                    {c.locked && <Lock size={10} className="mr-1 inline" aria-label="Locked" />}
                    {fileName(t.sources.find((s) => s.id === c.sourceId)?.path ?? "")}
                    <div className="absolute inset-y-0 left-0 w-[7px] cursor-ew-resize hover:bg-white/40" onPointerDown={(e) => grab(e, c, "trimStart")} />
                    <div className="absolute inset-y-0 right-0 w-[7px] cursor-ew-resize hover:bg-white/40" onPointerDown={(e) => grab(e, c, "trimEnd")} />
                  </div>
                ))}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
