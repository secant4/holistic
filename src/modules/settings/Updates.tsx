import { Download, RefreshCw } from "lucide-react";
import { cx, GlassButton, Marked } from "../../components/glass";
import { ago } from "../../lib/format";
import { usePick } from "../../lib/store";
import { checkForUpdates, installUpdate, useUpdates } from "../../lib/updates";
import { useVersion } from "../../lib/version";

export function Updates() {
  const u = useUpdates();
  const running = useVersion();
  const { capture, queue } = usePick("capture", "queue");
  const waits = capture?.state === "recording" ? "Possible again when the recording is finished." : queue ? "Possible again when the editor has finished exporting." : "";
  const status = { idle: "", checking: "Checking...", current: `Up to date, checked ${ago(u.checkedMs)}`, failed: u.error, available: "", downloading: "", installing: "" }[u.phase];
  const percent = u.progress === null ? null : Math.round(u.progress * 100);
  return (
    <div className="grid gap-4">
      <div className="flex items-center justify-between gap-4">
        <span>
          <Marked>{`Holistic v${running}`}</Marked>
          <span role="status" className={cx("label block min-h-[18px]", u.phase === "current" && "text-good")}>{status}</span>
        </span>
        {!u.version && <GlassButton icon={RefreshCw} disabled={u.phase === "checking"} className={cx(u.phase === "checking" && "[&_svg]:animate-spin")} onClick={checkForUpdates}><Marked>Check for updates</Marked></GlassButton>}
      </div>
      {u.version && (
        <section aria-label="Available update" className="grid gap-3 rounded-[12px] border border-(--hairline) bg-(--glass-2) p-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <strong className="font-semibold text-accent">Update available (v{u.version.replace(/^v/, "")})</strong>
            <GlassButton variant="primary" icon={Download} disabled={u.phase !== "available" || !!waits} onClick={installUpdate}>Install &amp; Restart</GlassButton>
          </div>
          {u.notes && <p className="max-h-44 overflow-auto break-words whitespace-pre-line select-text">{u.notes}</p>}
          {u.phase === "downloading" && (
            <div>
              <div role="progressbar" aria-label="Download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent ?? undefined} className="h-1.5 overflow-hidden rounded-full bg-(--line)">
                <div className="h-full origin-left rounded-full bg-accent transition-transform" style={{ transform: `scaleX(${u.progress ?? 0})` }} />
              </div>
              <span className="label mt-1.5 block tabular-nums">{percent === null ? "Downloading" : `Downloading, ${percent}%`}</span>
            </div>
          )}
          <p role="status" className={cx("label", u.error && "text-bad")}>
            {u.error || waits || (u.phase === "installing" ? "Installing. Holistic closes and opens again by itself." : `Holistic closes, updates and opens again.${capture?.replayArmed ? " The replay buffer is off afterwards." : ""}`)}
          </p>
        </section>
      )}
    </div>
  );
}
