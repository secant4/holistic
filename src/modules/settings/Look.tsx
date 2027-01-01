import { Check, Pipette, RotateCcw } from "lucide-react";
import { cx, GlassButton, Marked, Segmented, Slider } from "../../components/glass";
import type { Layout } from "../../lib/ipc";
import { ACCENTS, DOCK_PLACES, GLASS, LAYOUTS, navOf, previewGlass, RAIL_PLACES, THEMES, TRANSLUCENT, type Nav } from "../../lib/look";
import type { ReactNode } from "react";
import { usePick } from "../../lib/store";

const card = "glass press relative flex flex-col gap-2.5 p-2.5 text-left aria-checked:!border-accent";

export function ThemePicker() {
  const { settings, update } = usePick("settings", "update");
  const now = settings!.appearance.theme;
  return (
    <div role="radiogroup" aria-label="Appearance" className="grid grid-cols-4 gap-3">
      {THEMES.map((t) => (
        <button key={t.id} type="button" role="radio" aria-checked={t.id === now} className={card} onClick={() => update((s) => void Object.assign(s.appearance, { theme: t.id, accent: "" }))}>
          <span aria-hidden className="flex h-[72px] w-full gap-1.5 overflow-hidden rounded-[9px] border border-(--hairline) p-2" style={{ background: t.back }}>
            <span className="w-5 rounded-[5px]" style={{ background: t.panel }} />
            <span className="flex flex-1 flex-col gap-1.5 rounded-[5px] p-1.5" style={{ background: t.panel }}>
              <span className="h-1 w-3/5 rounded-full" style={{ background: t.ink }} />
              <span className="h-1 w-4/5 rounded-full opacity-40" style={{ background: t.ink }} />
              <span className="mt-auto h-2 w-7 rounded-full" style={{ background: t.accent }} />
            </span>
          </span>
          <span className="px-1 pb-0.5"><span className="block font-semibold"><Marked>{t.name}</Marked></span><span className="label block leading-snug">{t.hint}</span></span>
        </button>
      ))}
    </div>
  );
}

export function AccentPicker() {
  const { settings, update } = usePick("settings", "update");
  const { accent, theme } = settings!.appearance;
  const set = (hex: string) => update((s) => void (s.appearance.accent = hex));
  const own = THEMES.find((t) => t.id === theme)!.accent;
  const custom = accent && !ACCENTS.some((a) => a.hex === accent);
  const dot = "press flex size-7 items-center justify-center rounded-full border border-(--hairline)";
  const tick = <Check size={14} strokeWidth={3} color="#07111f" aria-hidden />;
  return (
    <div role="radiogroup" aria-label="Accent color" className="flex flex-wrap items-center gap-2">
      <button type="button" role="radio" aria-checked={!accent} title="The theme's own" aria-label="The theme's own" onClick={() => set("")} className={cx(dot, "!w-auto gap-2 !pr-3 pl-1.5 text-[12px]")}>
        <span className="flex size-4 items-center justify-center rounded-full" style={{ background: own }} />{accent ? "Theme" : <span className="text-accent">Theme</span>}
      </button>
      {ACCENTS.map((a) => <button key={a.hex} type="button" role="radio" aria-checked={accent === a.hex} title={a.name} aria-label={a.name} onClick={() => set(a.hex)} className={dot} style={{ background: a.hex }}>{accent === a.hex && tick}</button>)}
      <label title="Your own color" className={cx(dot, "relative overflow-hidden")} style={custom ? { background: accent } : undefined}>
        {custom ? tick : <Pipette size={13} className="text-dim" aria-hidden />}
        <input key={accent} type="color" aria-label="Your own color" defaultValue={accent || own} className="absolute inset-0 opacity-0" onBlur={(e) => e.target.value !== (accent || own) && set(e.target.value)} />
      </label>
    </div>
  );
}

const GLASSY = TRANSLUCENT.map((id) => THEMES.find((t) => t.id === id)!.name).join(", ").replace(/, ([^,]+)$/, " and $1");
const percent = (v: number) => Math.round(v * 100);

export function GlassOpacity({ label }: { label: string }) {
  const { settings, update } = usePick("settings", "update");
  const { appearance, general } = settings!;
  const now = percent(appearance.glassOpacity);
  // Opaque at the moment: say why, and that the value is not lost.
  const off = !TRANSLUCENT.includes(appearance.theme)
    ? `${THEMES.find((t) => t.id === appearance.theme)!.name} is opaque. This is for ${GLASSY}.`
    : general.ecoMode ? `Eco Mode uses solid surfaces. Your ${now}% is back as soon as you switch it off.`
    : !general.transparency ? `Needs the translucent window above. Your ${now}% is kept.` : "";
  const save = (v: number) => update((s) => void (s.appearance.glassOpacity = v / 100));
  return (
    <div className="flex items-center gap-4">
      <div className="min-w-0 flex-1">
        <Slider label={label} value={now} min={percent(GLASS.min)} max={percent(GLASS.max)} disabled={!!off} format={(v) => `${v}%`} onPreview={(v) => previewGlass(v / 100)} onCommit={save} />
        <p className="label mt-1">{off || "Lower lets more of the desktop through. Text and borders get stronger there, so they stay readable."}</p>
      </div>
      <GlassButton icon={RotateCcw} disabled={!!off || now === percent(GLASS.base)} title={`Back to ${percent(GLASS.base)}%`} onClick={() => save(percent(GLASS.base))}>Reset</GlassButton>
    </div>
  );
}

/** The navigation and the page, in small. */
const SKETCH: Record<Nav, [string, string]> = {
  left: ["inset-y-2 left-2 w-4", "inset-y-2 right-2 left-8"], right: ["inset-y-2 right-2 w-4", "inset-y-2 right-8 left-2"],
  top: ["inset-x-2 top-2 h-2", "inset-x-2 top-6 bottom-2"], bottom: ["inset-x-2 bottom-2 h-2", "inset-x-2 top-2 bottom-6"],
  "dock-top": ["top-2 left-1/2 h-1.5 w-12 -translate-x-1/2 !rounded-full", "inset-x-2 top-5 bottom-2"],
  "dock-bottom": ["bottom-2 left-1/2 h-1.5 w-12 -translate-x-1/2 !rounded-full", "inset-x-2 top-2 bottom-5"], none: ["hidden", "inset-2"],
};
const Sketch = ({ nav }: { nav: Nav }) => (
  <span aria-hidden className="relative block h-[58px] w-full rounded-[9px] border border-(--hairline) bg-(--well)">
    <span className={cx("absolute rounded-[3px] bg-dim/70", SKETCH[nav][0])} />
    <span className={cx("absolute rounded-[3px] bg-dim/25", SKETCH[nav][1])} />
  </span>
);

export function LayoutPicker() {
  const { settings, update } = usePick("settings", "update");
  const look = settings!.appearance;
  const set = (change: Partial<typeof look>) => update((s) => void Object.assign(s.appearance, change));
  const position: Record<Layout, ReactNode> = {
    rail: <Segmented label="Rail position" value={look.railPlacement} options={RAIL_PLACES} onChange={(railPlacement) => set({ railPlacement })} />,
    dock: <Segmented label="Dock position" value={look.dockPlacement} options={DOCK_PLACES} onChange={(dockPlacement) => set({ dockPlacement })} />,
    focus: <span className="label">None. The button next to the title leads back to Home.</span>,
  };
  return (
    <div className="grid gap-3">
      <div role="radiogroup" aria-label="Layout" className="grid grid-cols-3 gap-3">
        {LAYOUTS.map((l) => (
          <button key={l.id} type="button" role="radio" aria-checked={look.layout === l.id} className={card} onClick={() => set({ layout: l.id })}>
            <Sketch nav={navOf({ ...look, layout: l.id })} />
            <span className="px-1 pb-0.5"><span className="block font-semibold"><Marked>{l.name}</Marked></span><span className="label block leading-snug">{l.hint}</span></span>
          </button>
        ))}
      </div>
      <div className="flex h-8 items-center justify-between gap-4"><span><Marked>Position</Marked></span>{position[look.layout]}</div>
    </div>
  );
}
