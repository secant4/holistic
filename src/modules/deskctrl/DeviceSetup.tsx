import { useState } from "react";
import { Field, GlassButton, GlassModal, GlassPanel, Segmented, Select, TextField } from "../../components/glass";
import { api, type DeskChange } from "../../lib/ipc";
import { attempt, useApp } from "../../lib/store";
import { changed, describe, sleepOptions, takesDpi, type Shown } from "./battery";
import type { Devices } from "./useDevices";

/** Every change to a device goes through here: it lists what will happen and waits for a yes. */
export function ConfirmChanges({ device: d, changes, devices, onClose }: { device: Shown; changes: DeskChange[]; devices: Devices; onClose: (done: boolean) => void }) {
  const [busy, setBusy] = useState(false);
  const apply = async () => {
    setBusy(true);
    const setup = await attempt(api.desk.apply(d.model, changes));
    setBusy(false);
    if (!setup) return;
    devices.setSetup(d.model, setup);
    useApp.getState().toast(`${d.name} confirmed the change`);
    onClose(true);
  };
  return (
    <GlassModal title={`Change ${d.name}?`} onClose={() => onClose(false)}>
      <dl className="grid gap-1.5 tabular-nums">
        {changes.map((c) => { const { name, from, to } = describe(c, d.setup!); return <div key={c.what} className="flex justify-between gap-4"><dt className="text-dim">{name}</dt><dd>{from} → <strong className="font-semibold">{to}</strong></dd></div>; })}
      </dl>
      <p className="label mt-3">This is saved on the device itself and stays when Holistic is closed.{d.support !== "verified" && ` ${d.note}`}{d.app?.running && ` ${d.app.name} is running and may set its own values again.`}</p>
      <div className="mt-4 flex justify-end gap-2"><GlassButton variant="ghost" onClick={() => onClose(false)}>Cancel</GlassButton><GlassButton variant="primary" disabled={busy} onClick={apply}>Change device</GlassButton></div>
    </GlassModal>
  );
}

const WHAT = { dpi: "DPI", polling: "Polling rate", sleep: "Sleeps after", profile: "Profile" } as const;

/** What a device is set to right now. Editing only fills in the form; nothing is sent before the confirmation. */
export function DeviceSetup({ device: d, devices }: { device: Shown; devices: Devices }) {
  const s = d.setup!;
  const [draft, setDraft] = useState<Partial<Record<DeskChange["what"], number>>>({});
  const [confirm, setConfirm] = useState(false);
  // Builds the DPI box anew after a value the device does not take.
  const [typos, setTypos] = useState(0);
  const offered = (Object.keys(WHAT) as DeskChange["what"][]).filter((w) => s.can[w] !== "none");
  if (!offered.length) return null;
  const changes = changed(Object.entries(draft).map(([what, value]) => ({ what, value }) as DeskChange), s);
  const set = (what: DeskChange["what"]) => (value: number) => setDraft({ ...draft, [what]: value });
  const range = s.dpiSteps.length ? `${s.dpiSteps[0]!.min} to ${s.dpiSteps.at(-1)!.max}` : undefined;
  const setDpi = (text: string) => {
    const v = Number(text);
    if (takesDpi(s, v)) return set("dpi")(v);
    setTypos(typos + 1);
    useApp.getState().toast(`This device takes ${range} DPI${s.dpiSteps.length === 1 ? ` in steps of ${s.dpiSteps[0]!.step}` : ""}`, "error");
  };
  const field = (w: DeskChange["what"]) => {
    if (s.can[w] !== "write") return <div key={w}><span className="label mb-1 block">{WHAT[w]}</span><span className="tabular-nums">{describe({ what: w, value: 0 }, s).from}</span></div>;
    if (w === "dpi") return <Field key={w + typos} label={`DPI (${range})`}><TextField value={String(draft.dpi ?? s.dpi ?? "")} onCommit={setDpi} /></Field>;
    if (w === "profile") return <div key={w}><span className="label mb-1 block">{WHAT[w]}</span><Segmented label="Profile on the device" value={draft.profile ?? s.profile ?? -1} onChange={set(w)} options={Array.from({ length: s.profiles }, (_, value) => ({ value, label: String(value + 1) }))} /></div>;
    const options = w === "sleep" ? sleepOptions(s) : s.pollingOptions.map((value) => ({ value, label: `${value} Hz` }));
    return <Field key={w} label={WHAT[w]}><Select value={draft[w] ?? (w === "sleep" ? s.sleepSeconds : s.pollingHz) ?? options[0]?.value ?? 0} options={options} onChange={set(w)} /></Field>;
  };
  return (
    <GlassPanel title={`On the ${d.name}`}>
      <div className="grid items-end gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {offered.map(field)}
        {offered.some((w) => s.can[w] === "write") && <div className="flex gap-2"><GlassButton variant={changes.length ? "primary" : undefined} onClick={() => (changes.length ? setConfirm(true) : useApp.getState().toast("Pick a new value first"))}>Change…</GlassButton>{!!changes.length && <GlassButton variant="ghost" onClick={() => setDraft({})}>Reset</GlassButton>}</div>}
      </div>
      <p className="label mt-3">{s.note || "Read from the device. Nothing is sent to it until you confirm a change."}</p>
      {confirm && <ConfirmChanges device={d} changes={changes} devices={devices} onClose={(done) => { setConfirm(false); if (done) setDraft({}); }} />}
    </GlassPanel>
  );
}
