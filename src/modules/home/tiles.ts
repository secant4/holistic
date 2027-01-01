import type { AppId, Settings } from "../../lib/ipc";

type Home = Settings["home"];

/** What the start screen shows, in order. Settings cannot be hidden: in the Focus layout it would be out of reach. */
export function arrange(home: Home, available: AppId[]) {
  const known = home.order.filter((id): id is AppId => available.includes(id as AppId));
  const all = [...new Set([...known, ...available])];
  const hidden = all.filter((id) => home.hidden.includes(id) && id !== "settings");
  const shown = all.filter((id) => !hidden.includes(id));
  const pinned = shown.filter((id) => home.pinned.includes(id));
  return { pinned, rest: shown.filter((id) => !pinned.includes(id)), hidden };
}

/** Swaps a tile with its neighbour. Pinned tiles stay among themselves. */
export function move(home: Home, available: AppId[], id: AppId, by: -1 | 1): Home {
  const { pinned, rest, hidden } = arrange(home, available);
  const group = pinned.includes(id) ? pinned : rest;
  const at = group.indexOf(id);
  const other = group[at + by];
  if (at < 0 || !other) return home;
  [group[at], group[at + by]] = [other, id];
  // Tiles of modules that are switched off keep their place at the end.
  const off = home.order.filter((x) => !available.includes(x as AppId));
  return { ...home, order: [...pinned, ...rest, ...hidden, ...off] };
}

export const toggle = (list: string[], id: string) => (list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);
