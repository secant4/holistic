import { useEffect, useState } from "react";
import { GlassButton, Marked } from "../../components/glass";
import { headline } from "../../lib/crash";
import { when } from "../../lib/format";
import { api, type Incident } from "../../lib/ipc";
import { attempt, useApp } from "../../lib/store";

/** What crashed on this PC lately. Windows' log is only read while this is on screen. */
export function Crashes() {
  const [found, setFound] = useState<Incident[]>();
  useEffect(() => void attempt(api.crashes.list()).then((l) => setFound(l ?? [])), []);
  return (
    <div>
      <p className="label mb-2"><Marked>Crashes of Holistic, and crashes of the PC and its graphics driver in the last 30 days.</Marked></p>
      {!found ? <p className="label">Reading Windows' log.</p> : !found.length ? <p>None found.</p> : (
        <ul className="grid gap-1">
          {found.map((i) => (
            <li key={`${i.at} ${i.cause.kind}`} className="flex items-center gap-3">
              <span className="label w-36 shrink-0 tabular-nums">{when(i.at)}</span>
              <span className="min-w-0 flex-1 truncate" title={headline(i)}>{headline(i)}</span>
              <span className="label shrink-0">{!i.version ? "" : i.running.length ? "while Holistic was working" : "while Holistic was open"}</span>
              <GlassButton className="shrink-0" onClick={() => useApp.setState({ crash: { incident: i, held: false } })}>Why?</GlassButton>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
