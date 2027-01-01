import { useEffect, useState } from "react";
import { api, type Look, type Setup } from "../../lib/ipc";
import { attempt, usePick } from "../../lib/store";
import { merge, type Shown } from "./battery";

/** A mouse that sleeps is asked again this often, as long as the page is open and in front. */
const RETRIES = 6;
const RETRY_MS = 5000;

interface Data { canAsk: boolean; openRgb: boolean; paused: string | null; devices: Shown[] }

/** Read when the page opens and by hand. Coming back to the window only asks Windows, so a game never causes a look at a device. */
export function useDevices() {
  const { settings, update } = usePick("settings", "update");
  const [data, setData] = useState<Data>();
  const [busy, setBusy] = useState(false);
  const [tries, setTries] = useState(0);
  const load = async (look: Look) => {
    const asks = look !== "windows";
    if (asks) setBusy(true);
    const d = await attempt(api.desk.battery(look));
    if (d) setData((old) => ({ canAsk: d.canAsk, openRgb: d.openRgb, paused: asks ? d.paused : old?.paused ?? null, devices: merge(asks && !d.paused ? [] : old?.devices ?? [], d) }));
    if (asks) { setBusy(false); setTries((n) => (look === "retry" ? n + 1 : 0)); }
  };
  useEffect(() => {
    void load("open");
    const back = () => void load("windows");
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, []);
  const retrying = tries < RETRIES && !!data?.devices.some((d) => d.check === "asleep");
  useEffect(() => {
    if (!retrying || busy) return;
    const t = setTimeout(() => (document.hasFocus() ? void load("retry") : setTries(RETRIES)), RETRY_MS);
    return () => clearTimeout(t);
  }, [retrying, busy, tries]);
  return {
    data, busy, retrying, load,
    ask: settings!.deskctrl.askBattery,
    setAsk: (on: boolean) => update((s) => void (s.deskctrl.askBattery = on)).then(() => load("manual")),
    /** After a change the device answers with everything it is set to. */
    setSetup: (model: string, setup: Setup) => setData((old) => old && { ...old, devices: old.devices.map((d) => (d.model === model ? { ...d, setup } : d)) }),
  };
}
export type Devices = ReturnType<typeof useDevices>;
