const SKIP = new Set(["the", "of", "and", "a", "an", "in", "on", "for", "to"]);

/** One or two letters that stand for a game: "Wuthering Waves" is WW, "Deadlock" is De. */
export function monogram(game: string): string {
  const all = game.split(/[\s:_\-–.]+/).filter((w) => /[\p{L}\p{N}]/u.test(w));
  const words = all.filter((w) => !SKIP.has(w.toLowerCase()));
  const [a, b] = words.length ? words : all;
  const letters = (w = "") => [...w].filter((c) => /[\p{L}\p{N}]/u.test(c));
  if (b) return (letters(a)[0]! + letters(b)[0]!).toUpperCase();
  const [x = "?", y = ""] = letters(a);
  return x.toUpperCase() + y.toLowerCase();
}

/** A colour angle that belongs to this game for good. Steps of 24° keep neighbours apart. */
export function hue(game: string): number {
  let h = 2166136261;
  for (const c of game.trim().toLowerCase()) h = Math.imul(h ^ c.codePointAt(0)!, 16777619);
  return ((h >>> 0) % 15) * 24;
}
