import { describe, expect, it } from "vitest";
import cases from "../../../fixtures/timeline-cases.json";
import {
  clipsForSource, durationMs, emptyTimeline, endMs, historyReducer, newHistory, overlaps, snap, snapMove,
  split, trimEnd, trimStart, videoAt, type Edit, type History, type Source, type Timeline,
} from "./timeline";

type Raw = { start: number; in: number; out: number };
const span = (r: Raw) => ({ timelineStartMs: r.start, sourceInMs: r.in, sourceOutMs: r.out });

describe("math matches the shared fixtures", () => {
  it.each(cases.map((c, i) => [i, c.op, c] as const))("case %i: %s", (_, op, raw) => {
    const c = raw as any;
    if (op === "split") expect(split(span(c.clip), c.at)).toEqual(c.expect && c.expect.map(span));
    else if (op === "trimStart") expect(trimStart(span(c.clip), c.to)).toEqual(span(c.expect));
    else if (op === "trimEnd") expect(trimEnd(span(c.clip), c.to, c.sourceDuration)).toEqual(span(c.expect));
    else if (op === "overlap") expect(overlaps(span(c.clip), span(c.other))).toBe(c.expect);
    else if (op === "snap") expect(snap(c.t, c.points, c.threshold)).toBe(c.expect);
    else throw new Error(`unknown op ${op}`);
  });
});

const source: Source = { id: "s", path: "a.mp4", durationMs: 10_000, audioStreams: 2, proxyPath: null };
const ids = () => {
  let n = 0;
  return () => `id${++n}`;
};
const edit = (h: History, e: Edit) => historyReducer(h, { type: "edit", edit: e });
const at = (t: Timeline, track: string) => t.clips.filter((c) => c.trackId === track).map((c) => [c.timelineStartMs, endMs(c)]);

function loaded(count = 1) {
  const newId = ids();
  let h = newHistory();
  for (let i = 0; i < count; i++) h = edit(h, { type: "insert", source, clips: clipsForSource(h.present, source, newId) });
  return { h, newId };
}

describe("editing", () => {
  it("inserts linked video and audio, appended in order", () => {
    const { h } = loaded(2);
    for (const t of ["V1", "A1", "A2"]) expect(at(h.present, t)).toEqual([[0, 10_000], [10_000, 20_000]]);
    expect(h.present.sources).toHaveLength(1);
    expect(h.present.clips.find((c) => c.trackId === "A2")?.audioStream).toBe(1);
  });

  it("splits a linked group and relinks the right half separately", () => {
    const { h, newId } = loaded();
    const t = edit(h, { type: "split", id: h.present.clips[0]!.id, at: 4000, newId }).present;
    for (const k of ["V1", "A1", "A2"]) expect(at(t, k)).toEqual([[0, 4000], [4000, 10_000]]);
    expect(new Set(t.clips.map((c) => c.id)).size).toBe(6);
    expect(new Set(t.clips.map((c) => c.linkId)).size).toBe(2);
  });

  it("refuses overlapping moves and keeps history clean", () => {
    const { h } = loaded(2);
    expect(edit(h, { type: "move", id: h.present.clips[0]!.id, to: 500 })).toBe(h);
  });

  it("moves the group together and clamps at zero", () => {
    const { h } = loaded();
    const id = h.present.clips[0]!.id;
    const moved = edit(h, { type: "move", id, to: 3000, trackId: "V2" });
    expect(at(moved.present, "V2")).toEqual([[3000, 13_000]]);
    expect(at(moved.present, "A1")).toEqual([[3000, 13_000]]);
    expect(at(edit(moved, { type: "move", id, to: -500, trackId: "A3" }).present, "V2")).toEqual([[0, 10_000]]);
  });

  it("ripple delete closes the gap, plain delete leaves it", () => {
    const { h } = loaded(2);
    const id = h.present.clips[0]!.id;
    expect(at(edit(h, { type: "remove", id, ripple: true }).present, "A1")).toEqual([[0, 10_000]]);
    expect(at(edit(h, { type: "remove", id, ripple: false }).present, "A1")).toEqual([[10_000, 20_000]]);
  });

  it("locked tracks and clips cannot change", () => {
    const { h, newId } = loaded();
    const locked = edit(h, { type: "patchTrack", id: "A1", patch: { locked: true } });
    const id = h.present.clips[0]!.id;
    for (const e of [
      { type: "split", id, at: 4000, newId }, { type: "trimEnd", id, to: 5000 },
      { type: "move", id, to: 1 }, { type: "remove", id, ripple: false },
    ] as Edit[]) expect(edit(locked, e)).toBe(locked);
  });
});

describe("undo / redo", () => {
  it("walks back and forth, and a new edit drops the redo branch", () => {
    const { h, newId } = loaded();
    const id = h.present.clips[0]!.id;
    const a = edit(h, { type: "split", id, at: 4000, newId });
    const undone = historyReducer(a, { type: "undo" });
    expect(undone.present).toBe(h.present);
    expect(historyReducer(undone, { type: "redo" }).present).toBe(a.present);
    const branched = edit(undone, { type: "trimEnd", id, to: 5000 });
    expect(historyReducer(branched, { type: "redo" })).toBe(branched);
    expect(durationMs(branched.present)).toBe(5000);
  });

  it("does nothing at either end", () => {
    const h = newHistory();
    expect(historyReducer(h, { type: "undo" })).toBe(h);
    expect(historyReducer(h, { type: "redo" })).toBe(h);
  });

  it("proxies survive undo", () => {
    const { h } = loaded(2);
    const p = historyReducer(h, { type: "attachProxy", path: "a.mp4", proxyPath: "p.mp4" });
    expect(p.past).toHaveLength(2);
    expect(historyReducer(p, { type: "undo" }).present.sources[0]?.proxyPath).toBe("p.mp4");
  });
});

describe("playback and snapping", () => {
  it("shows the top video track", () => {
    const { h, newId } = loaded();
    const top = { ...h.present.clips[0]!, id: newId(), trackId: "V2", linkId: undefined, sourceOutMs: 1000, timelineStartMs: 2000 };
    const t = edit(h, { type: "insert", source, clips: [top] }).present;
    expect([0, 2000, 2999, 3000, 10_000].map((ms) => videoAt(t, ms)?.trackId)).toEqual(["V1", "V2", "V2", "V1", undefined]);
    expect(videoAt(emptyTimeline(), 0)).toBeUndefined();
  });

  it("snaps whichever edge is closer", () => {
    expect(snapMove(1010, 500, [1000], 50)).toBe(1000);
    expect(snapMove(1480, 500, [2000], 50)).toBe(1500);
    expect(snapMove(700, 500, [0], 50)).toBe(700);
  });
});
