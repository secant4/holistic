import { Copy, ExternalLink } from "lucide-react";
import { useMemo, useState } from "react";
import { cx, Field, GlassButton, GlassModal } from "../components/glass";
import { crashReport, explain } from "../lib/crash";
import { when } from "../lib/format";
import { api, type Incident } from "../lib/ipc";
import { openReport } from "../lib/openReport";
import { asText } from "../lib/report";
import { useApp } from "../lib/store";

/** Says what crashed, why, what can be done, and offers the report. Opens by itself after a crash, and from Settings. */
export function CrashReport({ incident, held }: { incident: Incident; held: boolean }) {
  const [note, setNote] = useState("");
  // Messages of the app would be behind the dialog.
  const [said, setSaid] = useState("");
  const { title, what, text, advice } = useMemo(() => explain(incident), [incident]);
  const report = useMemo(() => crashReport(incident, note), [incident, note]);
  const close = () => {
    useApp.setState({ crash: null });
    void api.crashes.told().catch(() => {});
  };
  const open = async () => {
    const problem = await openReport(report);
    if (problem) setSaid(problem);
    else close();
  };
  const copy = () => navigator.clipboard.writeText(`${report.title}\n\n${asText(report)}`).then(() => setSaid("Copied the whole report."), () => setSaid("The clipboard is not available."));
  return (
    <GlassModal title={title} onClose={close}>
      <form className="grid gap-4" onSubmit={(e) => { e.preventDefault(); void open(); }}>
        <div className="grid gap-2 leading-relaxed select-text">
          <p className="label">{incident.back ? `Last sign of life ${when(incident.at)}, back on ${when(incident.back)}` : when(incident.at)}</p>
          {what !== title && <p className="font-semibold">{what}</p>}
          {text.map((t) => <p key={t}>{t}</p>)}
          {held && <p className="text-warn">The replay buffer was left off this time, so that it does not happen again right away. You can switch it on in Capture.</p>}
        </div>
        <section className="select-text">
          <h3 className="mb-1 font-semibold">What you can try</h3>
          <ul className="grid list-disc gap-1 pl-4 leading-relaxed text-dim">{advice.map((a) => <li key={a}>{a}</li>)}</ul>
        </section>
        <Field label="What were you doing? (optional)"><textarea className="field" rows={2} maxLength={400} value={note} onChange={(e) => setNote(e.target.value)} placeholder="Playing for an hour, then the screen went black" /></Field>
        <details>
          <summary className="label hover:text-ink">Facts that go into the report: no names, folders or files</summary>
          <pre aria-label="Facts in the report" className="mt-1 max-h-60 overflow-auto rounded-[10px] bg-(--well) p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-dim select-text">{report.diagnostics}</pre>
        </details>
        <p role="status" className={cx("text-accent", !said && "hidden")}>{said}</p>
        <p className="label">Opens a filled-in form in your browser. You need a GitHub account, and issues are public. Nothing is sent until you submit it there.</p>
        <div className="flex flex-wrap justify-end gap-2">
          <GlassButton icon={Copy} onClick={copy}>Copy Report</GlassButton>
          <GlassButton variant="primary" type="submit" icon={ExternalLink}>Report on GitHub</GlassButton>
        </div>
      </form>
    </GlassModal>
  );
}
