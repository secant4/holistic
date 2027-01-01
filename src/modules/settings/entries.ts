import { score } from "../../lib/search";

export const TABS = ["Appearance", "Sound", "General", "Capture", "Storage", "Hotkeys", "Resources", "Diagnostics"] as const;
export type Tab = (typeof TABS)[number];

/** One setting as the search sees it. Settings with the same group share a panel. */
export interface Entry { id: string; tab: Tab; group: string; label: string; hint?: string; keywords?: string }

/** Best matches first, but settings of one panel stay together. */
export function find<E extends Entry>(entries: E[], query: string): E[] {
  const hits = entries.map((e) => ({ e, n: score(query, e.label, e.hint, `${e.keywords ?? ""} ${e.group} ${e.tab}`) })).filter((h) => h.n > 0);
  const best = new Map<string, number>();
  for (const { e, n } of hits) best.set(e.tab + e.group, Math.max(n, best.get(e.tab + e.group) ?? 0));
  const order = [...best].sort((a, b) => b[1] - a[1]).map(([k]) => k);
  return hits.sort((a, b) => order.indexOf(a.e.tab + a.e.group) - order.indexOf(b.e.tab + b.e.group)).map((h) => h.e);
}

/** Splits a list into panels, in order of first appearance. */
export function panels<E extends Entry>(entries: E[]): { key: string; tab: Tab; group: string; items: E[] }[] {
  const out: { key: string; tab: Tab; group: string; items: E[] }[] = [];
  for (const e of entries) {
    const key = `${e.tab}/${e.group}`;
    const panel = out.find((p) => p.key === key);
    if (panel) panel.items.push(e);
    else out.push({ key, tab: e.tab, group: e.group, items: [e] });
  }
  return out;
}
