import type { Clip, SourceKind } from "../../lib/ipc";

export type Sort = "newest" | "oldest" | "longest" | "largest" | "rating" | "name";
/** Browser recordings count as desktop. Clips of unknown origin only show under "all". */
export type Kind = "all" | "game" | "desktop";
export interface ClipFilter {
  kind: Kind; text: string; game: string; tags: string[]; favorites: boolean; minRating: number; duplicates: boolean; sort: Sort;
}
export interface SmartFilter { name: string; filter: ClipFilter }

export const noFilter: ClipFilter = {
  kind: "all", text: "", game: "", tags: [], favorites: false, minRating: 0, duplicates: false, sort: "newest",
};

const SORTS: Record<Sort, (a: Clip, b: Clip) => number> = {
  newest: (a, b) => b.createdMs - a.createdMs,
  oldest: (a, b) => a.createdMs - b.createdMs,
  longest: (a, b) => (b.durationMs ?? 0) - (a.durationMs ?? 0),
  largest: (a, b) => b.sizeBytes - a.sizeBytes,
  rating: (a, b) => b.rating - a.rating || b.createdMs - a.createdMs,
  name: (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }),
};

export const isKind = (k: SourceKind, want: Kind) => want === "all" || k === want || (want === "desktop" && k === "browser");

/** Hashes that appear on more than one clip that still exists. */
export function duplicateHashes(clips: Clip[]): Set<string> {
  const seen = new Set<string>();
  const twice = new Set<string>();
  for (const c of clips) if (!c.missing) (seen.has(c.partialHash) ? twice : seen).add(c.partialHash);
  return twice;
}

/** Every search word must match somewhere; every selected tag must be present. */
export function filterClips(clips: Clip[], f: ClipFilter): Clip[] {
  const words = f.text.toLowerCase().split(/\s+/).filter(Boolean);
  const tags = f.tags.map((t) => t.toLowerCase());
  const twins = f.duplicates ? duplicateHashes(clips) : null;
  return clips
    .filter((c) => {
      // Filters saved by an older version have no kind.
      if (!isKind(c.sourceKind, f.kind ?? "all")) return false;
      if (f.favorites && !c.favorite) return false;
      if (c.rating < f.minRating) return false;
      if (f.game && c.gameName.toLowerCase() !== f.game.toLowerCase()) return false;
      if (twins && (c.missing || !twins.has(c.partialHash))) return false;
      const own = c.tags.map((t) => t.toLowerCase());
      if (!tags.every((t) => own.includes(t))) return false;
      const text = [c.name, c.gameName, c.notes, ...own].join("\n").toLowerCase();
      return words.every((w) => text.includes(w));
    })
    .sort(twins ? (a, b) => a.partialHash.localeCompare(b.partialHash) || SORTS[f.sort](a, b) : SORTS[f.sort]);
}
