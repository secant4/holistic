// Timeline model, math and the undoable reducer.
// The math mirrors src-tauri/src/modules/editor/timeline.rs; both run fixtures/timeline-cases.json.
export const MIN_CLIP_MS = 33;

export interface TimelineClip {
  id: string; sourceId: string; trackId: string;
  timelineStartMs: number; sourceInMs: number; sourceOutMs: number;
  volume: number; muted: boolean; locked: boolean; audioStream: number; linkId?: string;
}
export interface Track { id: string; kind: "video" | "audio"; name: string; muted: boolean; locked: boolean }
export interface Source { id: string; path: string; durationMs: number; audioStreams: number; proxyPath: string | null }
export interface Timeline { tracks: Track[]; clips: TimelineClip[]; sources: Source[] }

export const emptyTimeline = (): Timeline => ({
  tracks: [
    { id: "V1", kind: "video", name: "V1", muted: false, locked: false },
    { id: "V2", kind: "video", name: "V2", muted: false, locked: false },
    { id: "A1", kind: "audio", name: "A1 Game", muted: false, locked: false },
    { id: "A2", kind: "audio", name: "A2 Mic", muted: false, locked: false },
    { id: "A3", kind: "audio", name: "A3 Music", muted: false, locked: false },
  ],
  clips: [],
  sources: [],
});

type Span = Pick<TimelineClip, "timelineStartMs" | "sourceInMs" | "sourceOutMs">;

export const endMs = (c: Span) => c.timelineStartMs + c.sourceOutMs - c.sourceInMs;
export const durationMs = (t: Timeline) => t.clips.reduce((m, c) => Math.max(m, endMs(c)), 0);
export const overlaps = (a: Span, b: Span) => a.timelineStartMs < endMs(b) && b.timelineStartMs < endMs(a);

export function split<T extends Span>(c: T, at: number): [T, T] | null {
  if (at - c.timelineStartMs < MIN_CLIP_MS || endMs(c) - at < MIN_CLIP_MS) return null;
  const cut = c.sourceInMs + at - c.timelineStartMs;
  return [{ ...c, sourceOutMs: cut }, { ...c, timelineStartMs: at, sourceInMs: cut }];
}

export function trimStart<T extends Span>(c: T, to: number): T {
  const lo = Math.max(0, c.timelineStartMs - c.sourceInMs);
  const start = Math.max(lo, Math.min(to, endMs(c) - MIN_CLIP_MS));
  return { ...c, timelineStartMs: start, sourceInMs: c.sourceInMs + start - c.timelineStartMs };
}

export function trimEnd<T extends Span>(c: T, to: number, sourceDuration: number): T {
  const hi = c.timelineStartMs + sourceDuration - c.sourceInMs;
  const end = Math.min(hi, Math.max(to, c.timelineStartMs + MIN_CLIP_MS));
  return { ...c, sourceOutMs: c.sourceInMs + end - c.timelineStartMs };
}

export function snap(t: number, points: number[], threshold: number): number {
  let best = t;
  let distance = Infinity;
  for (const p of points) {
    const d = Math.abs(p - t);
    if (d <= threshold && (d < distance || (d === distance && p < best))) [best, distance] = [p, d];
  }
  return best;
}

/** Edges a dragged clip may stick to: zero, the playhead and every other clip's ends. */
export function snapPoints(t: Timeline, playhead: number, exclude: Set<string>): number[] {
  return [0, playhead, ...t.clips.filter((c) => !exclude.has(c.id)).flatMap((c) => [c.timelineStartMs, endMs(c)])];
}

/** Start position for a move, snapping whichever edge is closer. */
export function snapMove(start: number, length: number, points: number[], threshold: number): number {
  const byStart = snap(start, points, threshold);
  const byEnd = snap(start + length, points, threshold) - length;
  const [ds, de] = [Math.abs(byStart - start), Math.abs(byEnd - start)];
  if (ds === 0) return byEnd;
  return de === 0 || ds <= de ? byStart : byEnd;
}

const linked = (t: Timeline, id: string): TimelineClip[] => {
  const c = t.clips.find((c) => c.id === id);
  return c ? t.clips.filter((o) => o.id === id || (c.linkId && o.linkId === c.linkId)) : [];
};
export const linkedIds = (t: Timeline, id: string) => new Set(linked(t, id).map((c) => c.id));

const isLocked = (t: Timeline, c: TimelineClip) => c.locked || !!t.tracks.find((k) => k.id === c.trackId)?.locked;

/** Swap in changed clips, or refuse (null) if that would overlap something. */
function place(t: Timeline, changed: TimelineClip[]): Timeline | null {
  const by = new Map(changed.map((c) => [c.id, c]));
  const clips = t.clips.map((c) => by.get(c.id) ?? c);
  const clash = changed.some((a) => clips.some((b) => a.id !== b.id && a.trackId === b.trackId && overlaps(a, b)));
  return clash ? null : { ...t, clips };
}

export type Edit =
  | { type: "insert"; source: Source; clips: TimelineClip[] }
  | { type: "split"; id: string; at: number; newId: () => string }
  | { type: "trimStart" | "trimEnd"; id: string; to: number }
  | { type: "move"; id: string; to: number; trackId?: string }
  | { type: "remove"; id: string; ripple: boolean }
  | { type: "patchClip"; id: string; patch: Partial<Pick<TimelineClip, "volume" | "muted" | "locked">> }
  | { type: "patchTrack"; id: string; patch: Partial<Pick<Track, "muted" | "locked">> };

/** One edit. Returns the same object when the edit is not allowed, so nothing enters the history. */
export function applyEdit(t: Timeline, e: Edit): Timeline {
  switch (e.type) {
    case "insert": {
      const sources = t.sources.some((s) => s.id === e.source.id) ? t.sources : [...t.sources, e.source];
      return place({ ...t, sources, clips: [...t.clips, ...e.clips] }, e.clips) ?? t;
    }
    case "patchTrack":
      return { ...t, tracks: t.tracks.map((k) => (k.id === e.id ? { ...k, ...e.patch } : k)) };
    case "patchClip":
      return { ...t, clips: t.clips.map((c) => (c.id === e.id ? { ...c, ...e.patch } : c)) };
  }
  const group = linked(t, e.id);
  const main = group.find((c) => c.id === e.id);
  if (!main || group.some((c) => isLocked(t, c))) return t;
  switch (e.type) {
    case "split": {
      const link = group.length > 1 ? e.newId() : undefined;
      const halves = new Map<string, [TimelineClip, TimelineClip]>();
      for (const c of group) {
        const pair = split(c, e.at);
        if (pair) halves.set(c.id, [pair[0], { ...pair[1], id: e.newId(), linkId: link }]);
      }
      return halves.size ? { ...t, clips: t.clips.flatMap((c) => halves.get(c.id) ?? [c]) } : t;
    }
    case "trimStart":
    case "trimEnd": {
      const changed = group.map((c) => {
        const source = t.sources.find((s) => s.id === c.sourceId);
        return e.type === "trimStart" ? trimStart(c, e.to) : trimEnd(c, e.to, source?.durationMs ?? c.sourceOutMs);
      });
      return place(t, changed) ?? t;
    }
    case "move": {
      // The whole group shifts by the same amount, and never past zero.
      const first = Math.min(...group.map((c) => c.timelineStartMs));
      const delta = Math.max(e.to - main.timelineStartMs, -first);
      const target = t.tracks.find((k) => k.id === e.trackId);
      const from = t.tracks.find((k) => k.id === main.trackId);
      const trackId = target && target.kind === from?.kind && !target.locked ? target.id : main.trackId;
      if (delta === 0 && trackId === main.trackId) return t;
      const moved = group.map((c) => ({
        ...c,
        timelineStartMs: c.timelineStartMs + delta,
        trackId: c.id === main.id ? trackId : c.trackId,
      }));
      return place(t, moved) ?? t;
    }
    case "remove": {
      const gone = new Set(group.map((c) => c.id));
      const rest = { ...t, clips: t.clips.filter((c) => !gone.has(c.id)) };
      if (!e.ripple) return rest;
      // Close the gap on every unlocked track, unless that would push clips together.
      const length = endMs(main) - main.timelineStartMs;
      const shifted = rest.clips
        .filter((c) => c.timelineStartMs >= endMs(main) && !isLocked(t, c))
        .map((c) => ({ ...c, timelineStartMs: c.timelineStartMs - length }));
      return place(rest, shifted) ?? rest;
    }
  }
}

export interface History { past: Timeline[]; present: Timeline; future: Timeline[] }
export type HistoryAction =
  | { type: "edit"; edit: Edit }
  | { type: "undo" | "redo" }
  | { type: "load"; timeline: Timeline }
  /** Not an edit: proxies appear in the background and must not be undoable. */
  | { type: "attachProxy"; path: string; proxyPath: string };

const LIMIT = 200;
export const newHistory = (present = emptyTimeline()): History => ({ past: [], present, future: [] });

export function historyReducer(h: History, a: HistoryAction): History {
  switch (a.type) {
    case "edit": {
      const present = applyEdit(h.present, a.edit);
      return present === h.present ? h : { past: [...h.past, h.present].slice(-LIMIT), present, future: [] };
    }
    case "undo": {
      const present = h.past.at(-1);
      return present ? { past: h.past.slice(0, -1), present, future: [h.present, ...h.future] } : h;
    }
    case "redo": {
      const [present, ...future] = h.future;
      return present ? { past: [...h.past, h.present], present, future } : h;
    }
    case "load":
      return newHistory(a.timeline);
    case "attachProxy": {
      const attach = (t: Timeline): Timeline => ({
        ...t,
        sources: t.sources.map((s) => (s.path === a.path ? { ...s, proxyPath: a.proxyPath } : s)),
      });
      return { past: h.past.map(attach), present: attach(h.present), future: h.future.map(attach) };
    }
  }
}

/** Topmost visible video clip at a time; later video tracks cover earlier ones. */
export function videoAt(t: Timeline, ms: number): TimelineClip | undefined {
  for (const track of t.tracks.filter((k) => k.kind === "video" && !k.muted).reverse()) {
    const hit = t.clips.find((c) => c.trackId === track.id && !c.muted && c.timelineStartMs <= ms && ms < endMs(c));
    if (hit) return hit;
  }
  return undefined;
}

/** Video on V1 plus linked audio per stream (0 → A1, 1 → A2); audio-only files go on A3. Appended at the end. */
export function clipsForSource(t: Timeline, s: Source, newId: () => string, hasVideo = true): TimelineClip[] {
  const streams = Math.min(s.audioStreams, 2);
  const lanes = hasVideo ? ["V1", ...["A1", "A2"].slice(0, streams)] : ["A3"];
  const start = t.clips.filter((c) => lanes.includes(c.trackId)).reduce((m, c) => Math.max(m, endMs(c)), 0);
  const linkId = lanes.length > 1 ? newId() : undefined;
  return lanes.map((trackId, i) => ({
    id: newId(), sourceId: s.id, trackId, timelineStartMs: start, sourceInMs: 0, sourceOutMs: s.durationMs,
    volume: 1, muted: false, locked: false, audioStream: Math.max(0, i - 1), linkId,
  }));
}
