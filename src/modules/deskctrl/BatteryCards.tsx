import { BatteryWarning, Keyboard, Mouse, RefreshCw, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { cx, GlassBadge, GlassToggle, IconButton } from "../../components/glass";
import { api, type Batteries, type Battery } from "../../lib/ipc";
import { attempt, usePick } from "../../lib/store";
import { charge, displayName, level, link, pick, status } from "./battery";

const TONE = { unknown: "text-faint", low: "text-bad", fair: "text-warn", good: "text-good" };

function Card({ kind, battery: b, readMs }: { kind: Battery["kind"]; battery?: Battery; readMs: number }) {
  const Icon = kind === "mouse" ? Mouse : Keyboard;
  const percent = b?.percent ?? null;
  const state = level(percent);
  const about = b && status(b);
  return (
    <section aria-label={`${kind === "mouse" ? "Mouse" : "Keyboard"} battery`} className="glass flex items-center gap-5 p-5">
      <svg viewBox="0 0 64 64" className={cx("size-16 shrink-0", TONE[state])} fill="none" strokeWidth="5" aria-hidden>
        <circle cx="32" cy="32" r="28" stroke="var(--line)" strokeDasharray={percent === null ? "2 7" : undefined} />
        {percent !== null && <circle cx="32" cy="32" r="28" stroke="currentColor" strokeLinecap="round" pathLength={100} strokeDasharray={`${percent} 100`} transform="rotate(-90 32 32)" />}
        <Icon x={21} y={21} size={22} strokeWidth={1.6} className="text-dim" />
      </svg>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-display text-[16px] font-semibold" title={b && displayName(b)}>{b ? displayName(b) : kind === "mouse" ? "No mouse found" : "No keyboard found"}</span>
          {percent !== null && <span className={cx("ml-auto flex items-center gap-1.5 font-display text-[22px] leading-none font-semibold tabular-nums", state === "low" && "text-bad")}>{state === "low" && <BatteryWarning size={18} aria-label="Battery low" />}{percent}%</span>}
        </div>
        {about ? <div className="mt-1.5"><GlassBadge tone={about.tone}>{about.badge}</GlassBadge></div> : <p className="label mt-1">Connect one and read again.</p>}
        {b && about && (
          <p className="label mt-1.5 tabular-nums">
            {percent === null
              ? <>{link(b)}. {about.text}</>
              : <>{b.charging && <Zap size={12} className="mr-1 inline text-warn" aria-hidden />}{[charge(b) === "Not reported" ? "Charging state not reported" : charge(b), link(b), about.text, new Date(readMs).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })].join(", ")}</>}
          </p>
        )}
      </div>
    </section>
  );
}

/** Read when the page opens, when you come back to the window, and by hand. Never on a timer. */
export function BatteryCards() {
  const { settings, update } = usePick("settings", "update");
  const ask = settings!.deskctrl.askBattery;
  const [data, setData] = useState<Batteries>();
  const [help, setHelp] = useState(false);
  const load = () => attempt(api.desk.battery()).then((d) => d && setData(d));
  useEffect(() => {
    void load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, []);
  if (!data) return <div className="h-[142px]" />;
  const unknown = data.devices.some((d) => d.percent === null);
  return (
    <div className="grid gap-2">
      <div data-tour="battery" className="grid gap-3 md:grid-cols-2">
        {(["mouse", "keyboard"] as const).map((k) => <Card key={k} kind={k} battery={pick(data.devices, k)} readMs={data.readMs} />)}
      </div>
      <div className="flex items-center gap-2 px-1">
        {(unknown || ask) && <button type="button" className="label hover:text-ink" aria-expanded={help} onClick={() => setHelp(!help)}>{help ? "Hide" : "Why is a level missing?"}</button>}
        <span className="flex-1" />
        <IconButton label="Read battery levels again" icon={RefreshCw} onClick={load} />
      </div>
      {help && (
        <div className="glass enter grid gap-2 p-4">
          <p className="label max-w-[78ch]">Windows knows the battery of Bluetooth devices that publish it, and Holistic reads it from there without touching the device. Gaming mice and keyboards on their own receiver or a cable usually answer only to the maker's private commands. Those have to be written to the device, which Holistic never does.</p>
          {data.canAsk && <GlassToggle label="Also look on the device, read-only" hint="Reads the standard USB battery report if the device has one. Never opens keyboard or mouse input and never writes." checked={ask} onChange={(v) => update((s) => void (s.deskctrl.askBattery = v)).then(load)} />}
        </div>
      )}
    </div>
  );
}
