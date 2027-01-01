import { open, save } from "@tauri-apps/plugin-dialog";
import { Copy, Download, Keyboard, Lightbulb, Mouse, Plus, Trash2, Upload, X } from "lucide-react";
import { useEffect, useState } from "react";
import { GlassButton, cx, Empty, Field, IconButton, LoadState, GlassPanel, GlassBadge, Segmented, Select, TextField } from "../../components/glass";
import { api, useEvent, type Device, type Devices } from "../../lib/ipc";
import { attempt, usePick } from "../../lib/store";
import { changesFor, pick, SUPPORT as BADGES } from "./battery";
import { BatteryCards } from "./BatteryCards";
import { ConfirmChanges, DeviceSetup } from "./DeviceSetup";
import { duplicateProfile, exportProfile, importProfile, newProfile, POLLING_RATES, type Binding, type Profile } from "./profile";
import { useDevices } from "./useDevices";

const SUPPORT: Record<Device["support"], { text: string; tone: "good" | "warn" | "accent" | "neutral" }> = {
  softwareManaged: { text: "Profile Only", tone: "accent" },
  ...BADGES,
};
const ACTIONS = [{ value: "key", label: "Key" }, { value: "macro", label: "Macro" }, { value: "disabled", label: "Disabled" }] as const;

const hex = (n: number) => n.toString(16).toUpperCase().padStart(4, "0");

function UsbDetails({ usb }: { usb: NonNullable<Device["usb"]> }) {
  return (
    <div className="label mb-1 select-text">
      {usb.manufacturer && <div className="truncate" title={usb.manufacturer}>{usb.manufacturer}</div>}
      <div className="tabular-nums">VID {hex(usb.vid)}, PID {hex(usb.pid)}</div>
    </div>
  );
}

export default function DeskView() {
  const { settings, update, toast } = usePick("settings", "update", "toast");
  const [profiles, setProfiles] = useState<Profile[]>();
  const [error, setError] = useState<string>();
  const [devices, setDevices] = useState<Devices>();
  const [active, setActive] = useState<string | null>(null);
  const [selected, setSelected] = useState<string>();
  const [applying, setApplying] = useState(false);
  const { hidEnabled: hid, openRgb } = settings!.deskctrl;
  const connected = useDevices();
  const shown = (["mouse", "keyboard"] as const).flatMap((k) => pick(connected.data?.devices ?? [], k) ?? []);
  const mouse = shown.find((d) => d.setup && (d.setup.can.dpi === "write" || d.setup.can.polling === "write"));

  const loadProfiles = () => api.desk.profiles().then((p) => { setProfiles(p); setError(undefined); }, (e) => setError(String(e)));
  useEffect(() => {
    void loadProfiles();
    void attempt(api.desk.active()).then((a) => setActive(a ?? null));
  }, []);
  useEvent("desk://active", setActive);
  const loadDevices = () => attempt(api.desk.devices()).then((d) => d && setDevices(d));
  useEffect(() => void loadDevices(), []);

  if (!profiles) return <LoadState error={error} retry={loadProfiles} />;
  const p = profiles.find((x) => x.id === selected) ?? profiles[0];
  const store = async (next: Profile) => {
    const list = await attempt(api.desk.save(next));
    if (list) setProfiles(list);
    return !!list;
  };
  const add = async (next: Profile) => {
    if (await store(next)) setSelected(next.id);
  };
  const change = (patch: Partial<Profile>) => p && void store({ ...p, ...patch });
  const setBinding = (i: number, patch: Partial<Binding>) =>
    change({ bindings: p!.bindings.map((b, n) => (n === i ? { ...b, ...patch } : b)) });

  const doImport = async () => {
    const path = await open({ filters: [{ name: "DeskCtrl profile", extensions: ["json"] }] });
    if (path) await attempt(api.desk.readFile(path).then((text) => add(importProfile(text))));
  };
  const doExport = async () => {
    const path = await save({ defaultPath: `${p!.name.replace(/[<>:"/\\|?*]/g, "_")}.json`, filters: [{ name: "DeskCtrl profile", extensions: ["json"] }] });
    if (path && (await attempt(api.desk.writeFile(path, exportProfile(p!)).then(() => true)))) toast("Profile exported");
  };
  const applyProfile = () => {
    if (changesFor(p!, mouse!.setup!).length) setApplying(true); else toast(`${mouse!.name} is already set to what it can take from this profile`);
  };
  const paint = () => attempt(api.desk.paint(p!.lightingColor)).then((n) => n !== undefined && toast(n ? `OpenRGB set ${n} ${n === 1 ? "device" : "devices"}` : "OpenRGB knows no device with lights", n ? undefined : "error"));
  const addExe = (text: string) => {
    const exe = text.trim();
    if (!/^[^\\/:*?"<>|]+\.exe$/i.test(exe)) return toast("Enter a program name such as WutheringWaves.exe", "error");
    const owner = profiles.find((x) => x.executables.some((e) => e.toLowerCase() === exe.toLowerCase()));
    if (owner) return toast(`${exe} already switches to ${owner.name}`, "error");
    change({ executables: [...p!.executables, exe] });
  };

  return (
    <div className="grid gap-3">
    <BatteryCards devices={connected} />
    {shown.filter((d) => d.setup).map((d) => <DeviceSetup key={d.model} device={d} devices={connected} />)}
    {applying && p && mouse && <ConfirmChanges device={mouse} changes={changesFor(p, mouse.setup!)} devices={connected} onClose={() => setApplying(false)} />}
    <div className="grid items-start gap-3 lg:grid-cols-[250px_1fr]">
      <div className="grid gap-3">
        <div data-tour="profiles"><GlassPanel title="Profiles" actions={<><IconButton label="Import profile" icon={Upload} onClick={doImport} /><IconButton label="New profile" icon={Plus} onClick={() => add(newProfile())} /></>}>
          <ul className="grid gap-1">
            {profiles.map((x) => (
              <li key={x.id}>
                <button type="button" onClick={() => setSelected(x.id)} aria-current={x.id === p?.id} className={cx("flex h-9 w-full items-center gap-2.5 rounded-[9px] px-2.5 text-left", x.id === p?.id ? "bg-(--glass-2)" : "text-dim hover:text-ink")}>
                  <span className="size-2.5 shrink-0 rounded-full" style={{ background: x.lightingColor }} />
                  <span className="flex-1 truncate">{x.name}</span>
                  {x.id === active && <GlassBadge tone="good">Active</GlassBadge>}
                </button>
              </li>
            ))}
            {!profiles.length && <li className="label">No profiles yet.</li>}
          </ul>
        </GlassPanel></div>
        <GlassPanel title="Devices">
          <ul className="grid gap-2.5">
            {devices?.devices.map((d) => (
              <li key={d.id} className="flex items-start gap-2.5">
                {d.kind === "mouse" ? <Mouse size={15} className="mt-0.5 text-dim" /> : <Keyboard size={15} className="mt-0.5 text-dim" />}
                <div className="min-w-0"><div className="truncate" title={d.name}>{d.name}</div>{d.usb && <UsbDetails usb={d.usb} />}<GlassBadge tone={SUPPORT[d.support].tone}>{SUPPORT[d.support].text}</GlassBadge></div>
              </li>
            ))}
          </ul>
          <div className="mt-3">
            {devices?.hidCompiled
              ? <GlassButton onClick={() => update((s) => void (s.deskctrl.hidEnabled = !hid)).then(loadDevices)}>{hid ? "Stop listing USB devices" : "List USB devices"}</GlassButton>
              : <p className="label">This build was made without the HID adapter.</p>}
          </div>
        </GlassPanel>
      </div>

      {!p ? (
        <GlassPanel><Empty icon={Keyboard} title="Create your first profile">Keep DPI, polling and key layouts per game, and switch automatically when the game is in front.<GlassButton variant="primary" onClick={() => add(newProfile())}>New profile</GlassButton></Empty></GlassPanel>
      ) : (
        <div key={p.id} className="grid gap-3">
          <p className="label px-1">{mouse ? `Profiles switch with your games and change nothing by themselves. Apply… sets DPI and polling rate on the ${mouse.name}, after you confirm.` : "Profiles hold targets and switch with your games. They change nothing on your devices, so set the same values there."} Key and button maps are notes: Holistic remaps nothing.</p>
          <GlassPanel title={p.name} actions={<>{mouse && <GlassButton onClick={applyProfile}>Apply to mouse…</GlassButton>}<IconButton label="Duplicate" icon={Copy} onClick={() => add(duplicateProfile(p))} /><IconButton label="Export" icon={Download} onClick={doExport} /><IconButton label="Delete profile" icon={Trash2} onClick={async () => { const l = await attempt(api.desk.remove(p.id)); if (l) { setProfiles(l); toast(`Deleted ${p.name}`); } }} /></>}>
            <div className="grid gap-4 md:grid-cols-2">
              <Field label="Name"><TextField value={p.name} onCommit={(name) => name.trim() && change({ name: name.trim() })} /></Field>
              <Field label="Lighting color"><input key={p.lightingColor} type="color" defaultValue={p.lightingColor} onBlur={(e) => e.target.value !== p.lightingColor && change({ lightingColor: e.target.value })} className="h-[30px] w-16 rounded-lg bg-transparent" /></Field>
              {openRgb && <div className="-mt-2 md:col-start-2"><GlassButton icon={Lightbulb} onClick={paint} title="Gives every device OpenRGB controls this color">Set color with OpenRGB</GlassButton></div>}
              {!openRgb && connected.data?.openRgb && <div className="-mt-2 md:col-start-2"><GlassButton icon={Lightbulb} onClick={() => update((s) => void (s.deskctrl.openRgb = true))} title="Lets Holistic talk to OpenRGB's server on this PC">Use OpenRGB for colors</GlassButton></div>}
              <div>
                <span className="label mb-1 block">DPI stages</span>
                <div className="flex flex-wrap gap-1.5">
                  {p.dpiStages.map((d, i) => (
                    <span key={`${d}-${i}`} className={cx("control !px-1.5", i === p.activeDpi && "!border-accent/60 text-accent")}>
                      <button type="button" title="Use this stage" onClick={() => change({ activeDpi: i })} className="px-1 tabular-nums">{d}</button>
                      {p.dpiStages.length > 1 && <button type="button" aria-label={`Remove ${d} DPI`} className="text-faint hover:text-ink" onClick={() => change({ dpiStages: p.dpiStages.filter((_, n) => n !== i), activeDpi: Math.max(0, p.activeDpi - (i <= p.activeDpi ? 1 : 0)) })}><X size={12} /></button>}
                    </span>
                  ))}
                  {p.dpiStages.length < 10 && <div className="w-20"><TextField value="" clear placeholder="Add DPI" aria-label="Add DPI stage" onCommit={(v) => { const n = Number(v); if (Number.isInteger(n) && n >= 50 && n <= 50_000) change({ dpiStages: [...p.dpiStages, n] }); else toast("DPI must be between 50 and 50000", "error"); }} /></div>}
                </div>
              </div>
              <div>
                <span className="label mb-1 block">Polling rate (Hz)</span>
                <Segmented label="Polling rate" value={p.pollingHz} onChange={(pollingHz) => change({ pollingHz })} options={POLLING_RATES.map((v) => ({ value: v, label: v < 1000 ? String(v) : `${v / 1000}k` }))} />
              </div>
              <div className="md:col-span-2">
                <span className="label mb-1 block">Switch automatically for</span>
                <div className="flex flex-wrap items-center gap-1.5">
                  {p.executables.map((e) => (
                    <span key={e} className="control !pr-2">{e}<button type="button" aria-label={`Remove ${e}`} className="text-faint hover:text-ink" onClick={() => change({ executables: p.executables.filter((x) => x !== e) })}><X size={12} /></button></span>
                  ))}
                  <div className="w-60"><TextField value="" clear placeholder="VALORANT-Win64-Shipping.exe" aria-label="Add program" onCommit={addExe} /></div>
                </div>
              </div>
              <div className="md:col-span-2"><Field label="Notes"><textarea key={p.notes} className="field" rows={2} defaultValue={p.notes} onBlur={(e) => e.target.value !== p.notes && change({ notes: e.target.value })} /></Field></div>
            </div>
          </GlassPanel>
          <GlassPanel title="Key and button map" actions={<GlassButton icon={Plus} onClick={() => change({ bindings: [...p.bindings, { input: `Button ${p.bindings.length + 1}`, action: "key", value: "" }] })}>Add</GlassButton>}>
            {!p.bindings.length && <p className="label">Nothing mapped.</p>}
            <div className="grid gap-2">
              {p.bindings.map((b, i) => (
                <div key={i} className="grid grid-cols-[1fr_120px_1.6fr_30px] gap-2">
                  <TextField value={b.input} aria-label="Input" onCommit={(input) => input.trim() && setBinding(i, { input: input.trim() })} />
                  <Select aria-label="Action" value={b.action} options={[...ACTIONS]} onChange={(action) => setBinding(i, { action })} />
                  {b.action === "disabled" ? <span /> : <TextField value={b.value} aria-label="Output" placeholder={b.action === "key" ? "Ctrl+Z" : "Q, 50ms, E"} onCommit={(value) => setBinding(i, { value })} />}
                  <IconButton label="Remove mapping" icon={X} onClick={() => change({ bindings: p.bindings.filter((_, n) => n !== i) })} />
                </div>
              ))}
            </div>
          </GlassPanel>
        </div>
      )}
    </div>
    </div>
  );
}
