import type { ReactNode } from "react";
import { cx, GlassBadge, GlassButton, GlassPanel } from "../../components/glass";
import { ago, bytes } from "../../lib/format";
import { api, type Budget, type Grab } from "../../lib/ipc";
import { attempt, useApp, usePick } from "../../lib/store";
import { VIEWS } from "../../shell/modules";

export const GRABS: Record<Grab, string> = {
  vsrcAmf: "AMD capture", ddagrabAmf: "Desktop Duplication on the GPU", ddagrabNvenc: "Desktop Duplication on the GPU", ddagrabCopy: "Desktop Duplication through memory", gdi: "GDI",
};

export const copyReport = () =>
  attempt(api.diagnostics().then((d) => navigator.clipboard.writeText(JSON.stringify({ ...d, resources: useApp.getState().sample, policy: useApp.getState().policy }, null, 2))).then(() => useApp.getState().toast("Copied")));

function Meter({ label, value, limit, format }: { label: string; value: number; limit: number | null; format: (v: number) => string }) {
  const over = limit !== null && value > limit;
  return (
    <div>
      <div className="flex items-baseline justify-between tabular-nums">
        <span className="label">{label}</span>
        <span><span className={cx("text-[17px] font-semibold", over && "text-warn")}>{format(value)}</span><span className="label"> {limit === null ? "no limit" : `of ${format(limit)}`}</span></span>
      </div>
      {limit !== null && (
        <div className="mt-1 h-1 overflow-hidden rounded-full bg-(--well)" role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={limit} aria-valuenow={Math.min(value, limit)} aria-valuetext={format(value)}>
          <div className={cx("h-full w-full origin-left rounded-full", over ? "bg-warn" : "bg-accent")} style={{ transform: `scaleX(${Math.min(1, value / limit)})` }} />
        </div>
      )}
    </div>
  );
}

function BudgetCard({ title, badge, budget, children }: { title: string; badge: ReactNode; budget: Budget; children: ReactNode }) {
  return (
    <GlassPanel title={title} actions={badge}>
      <div className="grid gap-3">
        <Meter label="CPU" value={budget.cpuPct} limit={budget.limitCpuPct} format={(v) => `${v.toFixed(1)}%`} />
        <Meter label="Memory" value={budget.ramBytes} limit={budget.limitRamBytes} format={bytes} />
        <dl className="grid grid-cols-[88px_1fr] gap-y-1.5 tabular-nums">
          <dt className="label">Workers</dt><dd>{budget.workers}</dd>
          {children}
        </dl>
      </div>
    </GlassPanel>
  );
}

/** Two sides of the app with opposite rules: the replay engine must stay small, the editor may use what it needs. */
export function Budgets() {
  const { sample } = usePick("sample");
  if (!sample) return null;
  const { replay, snapback, editor } = sample;
  const queue = sample.modules.find((m) => m.id === "editor")?.queueDepth ?? 0;
  return (
    <div className="grid gap-3 md:grid-cols-2">
      <BudgetCard title="Snapback and replay" budget={snapback} badge={<GlassBadge tone={replay ? "accent" : "neutral"}>{replay ? "Armed" : "Strict limit"}</GlassBadge>}>
        <dt className="label">Buffer</dt><dd>{replay ? `${Math.round(replay.seconds)} s, ${bytes(replay.bytes)} of ${bytes(replay.limitBytes)}` : "Off"}</dd>
        <dt className="label">Frames</dt><dd>{replay ? `${GRABS[replay.grab]}, ${replay.zeroCopy ? "never in system memory" : "copied through system memory"}` : "–"}</dd>
        <dd className="label col-span-2">The core process plus capture, which is all that is left in the tray. This window adds {bytes(sample.webviewRamBytes)} until you close it.</dd>
      </BudgetCard>
      <BudgetCard title="Editor" budget={editor} badge={<GlassBadge tone={editor.workers ? "accent" : "good"}>{editor.workers ? "Working" : "Released"}</GlassBadge>}>
        <dt className="label">Queue</dt><dd>{queue || "Empty"}</dd>
        <dt className="label">Preview</dt><dd>Released, it exists only while the Editor is open</dd>
        <dd className="label col-span-2">May use what it needs while you edit. Exports and proxies you started carry on after you leave; cancel them in the Editor's queue.</dd>
      </BudgetCard>
    </div>
  );
}

export function Usage() {
  const { sample } = usePick("sample");
  if (!sample) return <p className="label">Waiting for the first sample.</p>;
  return (
    <div>
      <dl className="mb-4 flex flex-wrap items-end gap-x-9 gap-y-2">
        {[["CPU", `${sample.cpuPct.toFixed(1)}%`], ["Memory", bytes(sample.ramBytes)], ["Core process", bytes(sample.coreRamBytes)], ["WebView2", bytes(sample.webviewRamBytes)]].map(([k, v]) => (
          <div key={k}><dt className="label">{k}</dt><dd className="text-[19px] font-semibold tabular-nums">{v}</dd></div>
        ))}
        <GlassButton className="ml-auto" onClick={copyReport}>Copy diagnostics</GlassButton>
      </dl>
      <table className="w-full text-left tabular-nums">
        <thead className="label"><tr>{["Module", "Workers", "Last activity", "Queue", "Cache", "FFmpeg CPU", "FFmpeg memory"].map((h) => <th key={h} className="pb-1.5 font-normal">{h}</th>)}</tr></thead>
        <tbody>
          {sample.modules.map((m) => (
            <tr key={m.id} className={cx("border-t border-(--line)", !m.enabled && "text-faint")}>
              <td className="py-1.5">{VIEWS[m.id].title}{!m.enabled && " (off)"}</td>
              <td>{m.workers}</td><td>{m.lastPollMs ? ago(m.lastPollMs) : "–"}</td><td>{m.queueDepth || "–"}</td>
              <td>{m.cacheBytes ? bytes(m.cacheBytes) : "–"}</td>
              <td>{m.childRamBytes ? `${m.childCpuPct.toFixed(1)}%` : "–"}</td><td>{m.childRamBytes ? bytes(m.childRamBytes) : "–"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="label mt-3">Modules share one process, so CPU and memory per module cover only the FFmpeg processes each one starts. Memory is what each process has for itself, the figure Task Manager shows.</p>
    </div>
  );
}

export function EcoTable() {
  const { policy, settings } = usePick("policy", "settings");
  const { froobies: f, resources: r, general } = settings!;
  const eco = !!policy?.eco;
  return (
    <table className="w-full text-left">
      <thead className="label"><tr><th className="pb-1.5 font-normal">What changes</th>{["Normal", "Eco"].map((h) => <th key={h} className={cx("pb-1.5 font-normal", (h === "Eco") === eco && "text-accent")}>{h}{(h === "Eco") === eco && " (now)"}</th>)}</tr></thead>
      <tbody>
        {[
          ["Blur and translucency", general.transparency ? "On" : "Off in Appearance", "Off"],
          ["Motion", "Springs", "Plain fades"],
          ["Offer checks", `Every ${f.pollMinutes} min`, f.ecoPollMinutes ? `Every ${f.ecoPollMinutes} min` : "By hand"],
          ["Exports at once", String(r.maxExportWorkers), "1"],
          ["Resource readings", `Every ${r.sampleSeconds} s here, ${Math.max(5, r.sampleSeconds)} s elsewhere`, `Every ${Math.max(10, r.sampleSeconds)} s`],
          ["New thumbnails", "While Snapback is open", "Off"],
          ["Folder watching", "Always", "While Snapback is open"],
          ["Foreground game check, while DeskCtrl is open", "Every 2 s", "Every 5 s"],
          ["Update check when Holistic starts", general.checkUpdates ? "Once" : "Off in General", "Off"],
        ].map(([k, a, b]) => <tr key={k} className="border-t border-(--line)"><td className="py-1.5 text-dim">{k}</td><td>{a}</td><td>{b}</td></tr>)}
      </tbody>
    </table>
  );
}
