import type { AppId, Settings, ViewId } from "../lib/ipc";
import { available } from "./modules";

export interface Step {
  view: ViewId;
  /** Marks the part of the page to point at, as `data-tour="…"`. */
  target?: string;
  title: string;
  text: string;
  /** Something to do in the marked part, which then takes clicks. */
  task?: string;
  /** Drawn inside the card. */
  extra?: "origins" | "discord" | "battery";
}

const STEPS: Step[] = [
  { view: "home", target: "tiles", title: "This is Home", text: "Every tile opens one part of Holistic. Customize, below the tiles, hides, pins and reorders them." },
  { view: "home", target: "eco", title: "Eco Mode", text: "One switch for less CPU and GPU use: no glass blur, plain fades, slower background checks. Your replay buffer keeps running.", task: "Switch it on, then off again" },
  { view: "snapback", target: "kinds", title: "Games and desktop, kept apart", text: "Each game gets its own color and letters. Desktop and browser recordings stay grey. If one is filed wrong, open the clip and change it under From.", task: "Show only Games, then All", extra: "origins" },
  { view: "editor", target: "export", title: "Cut, then export", text: "Send a clip here from Snapback, or add media above. The Discord presets lower the resolution until the file fits the upload limit." },
  { view: "editor", title: "Straight into Discord", text: "With a Discord preset, the finished file goes to your clipboard.", task: "Try it here. This is only practice, nothing is exported.", extra: "discord" },
  { view: "deskctrl", target: "battery", title: "Mouse and keyboard battery", text: "Holistic shows the level Windows knows. If there is none, it can ask many gaming mice directly, once you allow that. The badge says where a level comes from.", extra: "battery" },
  { view: "deskctrl", target: "profiles", title: "A profile per game", text: "Keep DPI, polling rate and key layout for each game. Holistic shows the right one while that game is in front. It does not change the device." },
  { view: "home", title: "That was the tour", text: "You can start it again from Home, or in Settings under General." },
];

/** Leaves out modules that are switched off. */
export function stepsFor(modules: Settings["modules"]): Step[] {
  const on = available(modules);
  return STEPS.filter((s) => s.view === "home" || on.includes(s.view as AppId));
}

export interface Box { x: number; y: number; w: number; h: number }
const GAP = 16;
const EDGE = 12;

/** Where the card goes: below the target, else above, right or left of it, else in the middle. Always inside the window. */
export function place(target: Box | null, card: { w: number; h: number }, view: { w: number; h: number }): { x: number; y: number } {
  const clamp = (v: number, size: number, max: number) => Math.round(Math.max(EDGE, Math.min(v, max - size - EDGE)));
  const middle = { x: clamp((view.w - card.w) / 2, card.w, view.w), y: clamp((view.h - card.h) / 2, card.h, view.h) };
  if (!target) return middle;
  const x = clamp(target.x + target.w / 2 - card.w / 2, card.w, view.w);
  const y = clamp(target.y + target.h / 2 - card.h / 2, card.h, view.h);
  const below = target.y + target.h + GAP;
  const above = target.y - GAP - card.h;
  const right = target.x + target.w + GAP;
  const left = target.x - GAP - card.w;
  if (below + card.h + EDGE <= view.h) return { x, y: Math.round(below) };
  if (above >= EDGE) return { x, y: Math.round(above) };
  if (right + card.w + EDGE <= view.w) return { x: Math.round(right), y };
  if (left >= EDGE) return { x: Math.round(left), y };
  return middle;
}
