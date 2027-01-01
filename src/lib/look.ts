import { ecoAttributes } from "./eco";
import type { DockPlacement, Layout, Policy, RailPlacement, Settings, Theme } from "./ipc";

/**
 * `back` is the darkest (or lightest) surface text stands on; the rest is for the preview. Same values as in index.css.
 * `glass` themes let the desktop through and follow the opacity; same list as `glassy` in settings.rs.
 */
export const THEMES: { id: Theme; name: string; hint: string; back: string; panel: string; ink: string; accent: string; glass?: boolean; light?: boolean }[] = [
  { id: "liquid", glass: true, name: "Liquid Glass", hint: "Translucent, with your desktop shining through", back: "#121722", panel: "#2a3246", ink: "#eef2f8", accent: "#7cc0ff" },
  { id: "aurora", glass: true, name: "Midnight Aurora", hint: "Navy and indigo glass with a cool rim", back: "#10122a", panel: "#252a54", ink: "#eef0ff", accent: "#93a8ff" },
  { id: "slate", glass: true, name: "Frosted Slate", hint: "Cool grey glass, a little denser", back: "#262e3b", panel: "#3f4a5c", ink: "#eef2f8", accent: "#8fb4d9" },
  { id: "obsidian", name: "Obsidian Matte", hint: "Warm charcoal without any transparency", back: "#151516", panel: "#29292c", ink: "#f0eeea", accent: "#e6b873" },
  { id: "daylight", glass: true, light: true, name: "Nordic Daylight", hint: "Bright and clear", back: "#eef1f6", panel: "#ffffff", ink: "#18202c", accent: "#2763c4" },
  { id: "parchment", glass: true, light: true, name: "Warm Parchment", hint: "Soft paper tones without glare", back: "#efe6d4", panel: "#faf5ea", ink: "#2a2319", accent: "#8f4818" },
  { id: "oled", name: "OLED Stealth", hint: "True black, lit only where needed", back: "#000000", panel: "#17191b", ink: "#eef2f8", accent: "#5ee0b5" },
  { id: "contrast", name: "High Contrast", hint: "Black and white with crisp borders", back: "#000000", panel: "#262626", ink: "#ffffff", accent: "#ffd94a" },
];
export const TRANSLUCENT: Theme[] = THEMES.filter((t) => t.glass).map((t) => t.id);
/** Limits and default of the opacity. Same values as in settings.rs and index.css. */
export const GLASS = { min: 0.25, max: 0.95, base: 0.65 };
export const LAYOUTS: { id: Layout; name: string; hint: string }[] = [
  { id: "dock", name: "Compact Dock", hint: "A floating pill with the modules" },
  { id: "rail", name: "Rail + Canvas", hint: "Names and icons along one edge" },
  { id: "focus", name: "Focus", hint: "Only the page; Home switches modules" },
];
export const RAIL_PLACES: { value: RailPlacement; label: string }[] = [{ value: "left", label: "Left" }, { value: "right", label: "Right" }, { value: "top", label: "Top" }, { value: "bottom", label: "Bottom" }];
export const DOCK_PLACES: { value: DockPlacement; label: string }[] = [{ value: "top", label: "Top" }, { value: "bottom", label: "Bottom" }];
/** Where the navigation is. The stylesheet arranges the window by it. */
export type Nav = RailPlacement | `dock-${DockPlacement}` | "none";
export const navOf = (a: Pick<Settings["appearance"], "layout" | "railPlacement" | "dockPlacement">): Nav =>
  a.layout === "rail" ? a.railPlacement : a.layout === "dock" ? `dock-${a.dockPlacement}` : "none";
export const ACCENTS: { hex: string; name: string }[] = [
  { hex: "#7cc0ff", name: "Sky" }, { hex: "#5ee0b5", name: "Mint" }, { hex: "#e6b873", name: "Amber" },
  { hex: "#ff9a76", name: "Coral" }, { hex: "#f08bb4", name: "Rose" }, { hex: "#b9a5f5", name: "Lilac" }, { hex: "#d5dae3", name: "Silver" },
];

export const clampGlass = (v: number) => (Number.isFinite(v) ? Math.round(Math.max(GLASS.min, Math.min(v, GLASS.max)) * 100) / 100 : GLASS.base);
let frame = 0;
let wanted = GLASS.base;
/** While the slider moves: one custom property, at most once per frame. Saving happens when it is let go. */
export function previewGlass(opacity: number) {
  wanted = clampGlass(opacity);
  frame ||= requestAnimationFrame(() => {
    frame = 0;
    document.documentElement.style.setProperty("--glass-opacity", String(wanted));
  });
}

/** Keeps the root attributes in step; the stylesheet does the rest. */
export function applyLook(look: Settings["appearance"], policy: Pick<Policy, "eco" | "blur" | "animations">, reducedMotion: boolean) {
  const { dataset, style } = document.documentElement;
  Object.assign(dataset, ecoAttributes(policy, reducedMotion), { theme: look.theme, tone: THEMES.find((t) => t.id === look.theme)?.light ? "light" : "dark" });
  cancelAnimationFrame(frame);
  frame = 0;
  // Set in Eco Mode too. Opaque surfaces do not use it, so the glass is back as it was the moment Eco Mode ends.
  style.setProperty("--glass-opacity", String(clampGlass(look.glassOpacity)));
  const own = look.accent ? accentFor(look.accent, look.theme) : null;
  for (const [name, value] of [["--accent", own?.accent], ["--color-on-accent", own?.onAccent]] as const) {
    if (value) style.setProperty(name, value);
    else style.removeProperty(name);
  }
}

const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const toHex = (c: number[]) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;
function luminance(hex: string) {
  const [r, g, b] = rgb(hex).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4)) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
export function contrast(a: string, b: string) {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** The chosen accent, shifted towards black or white until text in it can be read on this theme. */
export function accentFor(hex: string, theme: Theme): { accent: string; onAccent: string } {
  const back = (THEMES.find((t) => t.id === theme) ?? THEMES[0]!).back;
  const goal = luminance(back) > 0.4 ? 0 : 255;
  let accent = hex.toLowerCase();
  for (let i = 1; i <= 20 && contrast(accent, back) < 4.6; i++) accent = toHex(rgb(hex).map((v) => v + (goal - v) * (i / 20)));
  return { accent, onAccent: contrast(accent, "#07111f") >= contrast(accent, "#ffffff") ? "#07111f" : "#ffffff" };
}
