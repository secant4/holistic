import { describe, expect, it } from "vitest";
import type { Clip } from "../../lib/ipc";
import { filterClips, noFilter, type ClipFilter } from "./filter";

const clip = (id: number, c: Partial<Clip>): Clip => ({
  id, path: "", name: `clip ${id}`, sizeBytes: 0, createdMs: id, durationMs: null, width: null, height: null, fps: null,
  codec: null, audioStreams: 0, partialHash: `h${id}`, sourceKind: "unknown", gameName: "", notes: "", rating: 0, favorite: false, missing: false, tags: [], ...c,
});
const clips = [
  clip(1, { name: "Ace on Haven", sourceKind: "game", gameName: "VALORANT", tags: ["Ace", "funny"], rating: 5, favorite: true }),
  clip(2, { name: "Boss fight", sourceKind: "game", gameName: "Wuthering Waves", notes: "first ACE try", rating: 3 }),
  clip(3, { sourceKind: "browser", gameName: "valorant", partialHash: "h1" }),
  clip(4, { partialHash: "h2", missing: true }),
];
const run = (f: Partial<ClipFilter>) => filterClips(clips, { ...noFilter, ...f }).map((c) => c.id);

describe("Snapback filters", () => {
  it("defaults to everything, newest first, without touching the input", () => {
    expect(run({})).toEqual([4, 3, 2, 1]);
    expect(clips[0]!.id).toBe(1);
  });
  it("searches names, notes, games and tags, all words required", () => {
    expect(run({ text: "ace" })).toEqual([2, 1]);
    expect(run({ text: " ACE  haven " })).toEqual([1]);
    expect(run({ text: "ace nothing" })).toEqual([]);
  });
  it("combines game, tag, rating and favourite filters", () => {
    expect(run({ game: "Valorant" })).toEqual([3, 1]);
    expect(run({ tags: ["ace", "FUNNY"] })).toEqual([1]);
    expect(run({ tags: ["ace", "missing"] })).toEqual([]);
    expect(run({ minRating: 3, sort: "rating" })).toEqual([1, 2]);
    expect(run({ favorites: true })).toEqual([1]);
  });
  it("keeps games and desktop recordings apart", () => {
    expect(run({ kind: "game" })).toEqual([2, 1]);
    expect(run({ kind: "desktop" })).toEqual([3]);
    const { kind: _, ...old } = noFilter;
    expect(filterClips(clips, old as ClipFilter)).toHaveLength(4);
  });
  it("lists duplicates but ignores files that are gone", () => {
    expect(run({ duplicates: true })).toEqual([3, 1]);
  });
});
