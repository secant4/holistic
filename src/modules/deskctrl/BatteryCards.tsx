import { BatteryWarning, ExternalLink, Keyboard, Mouse, RefreshCw, ScanSearch, SearchCheck, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { cx, GlassBadge, GlassButton, GlassToggle, IconButton } from "../../components/glass";
import { ago } from "../../lib/format";
import { api, type Battery, type DeskPart } from "../../lib/ipc";
import { attempt, useApp } from "../../lib/store";
import { badges, charge, level, link, pick, reason, type Shown } from "./battery";
import { ProbeResult } from "./ProbeResult";
import type { Devices } from "./useDevices";

const TONE = { unknown: "text-faint", low: "text-bad", fair: "text-warn", good: "text-good" };
const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

function Card({ kind, battery: b, devices, openRgb, onProbe }: { kind: Battery["kind"]; battery?: Shown; devices: Devices; openRgb: boolean; onProbe: () => void }) {
  const { data, ask, setAsk, retrying } = devices;
  const eco = useApp((s) => s.settings!.general.ecoMode);
  const Icon = kind === "mouse" ? Mouse : Keyboard;
  const percent = b?.percent ?? null;
  // An old level is shown, but without the color of a real one.
  const shown = percent ?? b?.last?.percent ?? null;
  const state = level(percent);
  const paused = eco ? "Paused in Eco Mode" : undefined;
  return (
    <section aria-label={`${kind === "mouse" ? "Mouse" : "Keyboard"} battery`} className="glass flex items-start gap-5 p-5">
      <svg viewBox="0 0 64 64" className={cx("size-16 shrink-0", TONE[state])} fill="none" strokeWidth="5" aria-hidden>
        <circle cx="32" cy="32" r="28" stroke="var(--line)" strokeDasharray={shown === null ? "2 7" : undefined} />
        {shown !== null && <circle cx="32" cy="32" r="28" stroke="currentColor" strokeLinecap="round" pathLength={100} strokeDasharray={`${shown} 100`} transform="rotate(-90 32 32)" />}
        <Icon x={21} y={21} size={22} strokeWidth={1.6} className="text-dim" />
      </svg>
      <div className="min-w-0 flex-1">
        <div className="flex min-h-[22px] items-center gap-2">
          <span className="truncate font-display text-[16px] font-semibold" title={b?.name}>{b ? b.name : kind === "mouse" ? "No mouse found" : "No keyboard found"}</span>
          {shown !== null && <span className={cx("ml-auto flex items-center gap-1.5 font-display text-[22px] leading-none font-semibold tabular-nums", percent === null ? "text-faint" : state === "low" && "text-bad")}>{state === "low" && <BatteryWarning size={18} aria-label="Battery low" />}{shown}%</span>}
        </div>
        {!b && <p className="label mt-1">Connect one and read again.</p>}
        {b && (
          <>
            <div className="mt-1.5 flex flex-wrap gap-1.5">{badges(b, retrying, openRgb).map((x) => <span key={x.text} title={x.title} className="inline-flex"><GlassBadge tone={x.tone}>{x.text}</GlassBadge></span>)}</div>
            <p className="label mt-2 tabular-nums">
              {percent === null
                ? <>{b.last && `Level from ${ago(b.last.ms)}. `}{link(b)}. {reason(b, ask, data?.paused ?? null)}</>
                : <>{b.charging && <Zap size={12} className="mr-1 inline text-warn" aria-hidden />}{[charge(b), link(b), time(b.at)].join(", ")}</>}
            </p>
            <div className="mt-2.5 flex flex-wrap gap-2 empty:hidden">
              {percent === null && !b.probe && data?.canAsk && !ask && <GlassButton icon={SearchCheck} disabled={eco} onClick={() => setAsk(true)} title={paused ?? `Asks the device for its battery${b.talks ? " and settings" : ""}. Changes nothing on it. Stays switched on until you turn it off in Settings.`}>Try read-only HID check</GlassButton>}
              {b.probe && data?.canAsk && <GlassButton icon={ScanSearch} disabled={eco} onClick={onProbe} title={paused ?? "Lists what the keyboard says about itself. Sends nothing to it."}>Probe HID</GlassButton>}
              {b.app && <GlassButton icon={ExternalLink} onClick={() => attempt(api.desk.openApp(b.app!.id))}>Open {b.app.name}</GlassButton>}
            </div>
          </>
        )}
      </div>
    </section>
  );
}

export function BatteryCards({ devices }: { devices: Devices }) {
  const { data, busy, ask, setAsk, load } = devices;
  const useRgb = useApp((s) => s.settings!.deskctrl.openRgb);
  const [help, setHelp] = useState(false);
  const [parts, setParts] = useState<DeskPart[]>();
  const [lit, setLit] = useState<string[]>([]);
  // Whether OpenRGB runs is not worth a message here: without an answer there is just no badge.
  useEffect(() => { if (useRgb) api.desk.lights().then((l) => setLit(l.map((x) => x.model)), () => setLit([])); else setLit([]); }, [useRgb]);
  if (!data) return <div className="h-[142px]" />;
  const unknown = data.devices.some((d) => d.percent === null);
  return (
    <div className="grid gap-2">
      <div data-tour="battery" className="grid gap-3 md:grid-cols-2">
        {(["mouse", "keyboard"] as const).map((k) => {
          const b = pick(data.devices, k);
          return <Card key={k} kind={k} battery={b} devices={devices} openRgb={!!b?.model && lit.includes(b.model)} onProbe={() => attempt(api.desk.probe()).then((p) => p && setParts(p))} />;
        })}
      </div>
      <div className="flex items-center gap-3 px-1">
        {(unknown || ask) && <button type="button" className="label hover:text-ink" aria-expanded={help} onClick={() => setHelp(!help)}>{help ? "Hide" : "Why is a level missing?"}</button>}
        {ask && data.paused && !unknown && <span className="label">The HID check is paused {data.paused}.</span>}
        <span className="flex-1" />
        <IconButton label="Read battery levels again" icon={RefreshCw} disabled={busy} className={cx(busy && "[&_svg]:animate-spin")} onClick={() => load("manual")} />
      </div>
      {help && (
        <div className="glass enter grid gap-2 p-4">
          <p className="label max-w-[78ch]">Windows knows the battery of Bluetooth devices that publish it, and Holistic reads it from there without touching the device. Gaming mice and keyboards on a receiver or a cable usually answer only to their maker's commands. For the models it knows, Holistic can ask for the level directly. Any other device is left alone.</p>
          {data.canAsk && <GlassToggle label="Ask devices directly" hint="When you open DeskCtrl or read again. Pauses in Eco Mode and while a game or its anti-cheat runs. Reading changes nothing on a device; for changes you are asked each time." checked={ask} onChange={setAsk} />}
        </div>
      )}
      {parts && <ProbeResult parts={parts} onClose={() => setParts(undefined)} />}
    </div>
  );
}
