const words = (query: string) => query.toLowerCase().split(/\s+/).filter(Boolean);

/** How well a text fits: every word must occur somewhere. Higher is better, 0 is no match. */
export function score(query: string, label: string, hint = "", keywords = ""): number {
  const [l, rest] = [label.toLowerCase(), `${hint} ${keywords}`.toLowerCase()];
  let total = 0;
  for (const w of words(query)) {
    const at = l.indexOf(w);
    if (at === 0) total += 4;
    else if (at > 0) total += l[at - 1] === " " ? 3 : 2;
    else if (rest.includes(w)) total += 1;
    else return 0;
  }
  return total;
}

/** Cuts a text into pieces, marking those that match a word of the query. */
export function split(text: string, query: string): { text: string; hit: boolean }[] {
  const list = words(query).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (!list.length) return [{ text, hit: false }];
  return text.split(new RegExp(`(${list.join("|")})`, "gi")).map((t, i) => ({ text: t, hit: i % 2 === 1 })).filter((p) => p.text);
}
