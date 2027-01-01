import { CircleAlert, CircleCheck, CircleX, Download, FolderOpen, RefreshCw, type LucideIcon } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { cx, GlassButton, LoadState } from "../../components/glass";
import { api, type PreflightCheck } from "../../lib/ipc";
import { attempt, usePick } from "../../lib/store";
import { overall } from "./preflight";

const LOOK: Record<PreflightCheck["status"], { icon: LucideIcon; color: string; name: string }> = {
  ok: { icon: CircleCheck, color: "text-good", name: "Ready" },
  warn: { icon: CircleAlert, color: "text-warn", name: "Warning" },
  fail: { icon: CircleX, color: "text-bad", name: "Problem" },
};

export function PreflightSummary({ checks, onOpen }: { checks?: PreflightCheck[]; onOpen: () => void }) {
  const state = checks && overall(checks);
  const { icon: Icon, color } = LOOK[state?.status ?? "ok"];
  return (
    <GlassButton onClick={onOpen} disabled={!checks}>
      {state ? <Icon size={15} className={color} aria-hidden /> : <RefreshCw size={15} className="animate-spin" aria-hidden />}
      {state?.text ?? "Checking"}
    </GlassButton>
  );
}

/** The full list, with a way to fix what can be fixed from here. */
export function PreflightList({ checks, error, recheck }: { checks?: PreflightCheck[]; error?: string; recheck: () => Promise<unknown> }) {
  const { update, openSettings, toast } = usePick("update", "openSettings", "toast");
  const [busy, setBusy] = useState<"install" | "check" | null>(null);
  if (!checks) return <LoadState error={error} retry={recheck} />;

  const run = async (kind: "install" | "check", work: () => Promise<unknown>) => {
    setBusy(kind);
    await work();
    await recheck();
    setBusy(null);
  };
  const install = () => run("install", async () => {
    toast("Follow the steps in the installer window");
    await attempt(api.capture.installFfmpeg());
  });
  const locate = async () => {
    const path = await open({ filters: [{ name: "ffmpeg.exe", extensions: ["exe"] }] });
    if (path) await run("check", () => update((s) => void (s.paths.ffmpeg = path)));
  };

  return (
    <div>
      <ul className="grid gap-3">
        {checks.map((c) => {
          const { icon: Icon, color, name } = LOOK[c.status];
          return (
            <li key={c.id} className="flex items-start gap-3">
              <Icon size={17} className={cx("mt-px shrink-0", color)} aria-label={name} />
              <div className="min-w-0 flex-1">
                <div className="font-semibold">{c.label}</div>
                <div className="label wrap-anywhere select-text">{c.detail}</div>
                {c.id === "ffmpeg" && c.status === "fail" && (
                  <div className="mt-2.5">
                    <div className="flex flex-wrap gap-2">
                      <GlassButton variant="primary" icon={Download} disabled={!!busy} onClick={install}>{busy === "install" ? "Installing" : "Install FFmpeg"}</GlassButton>
                      <GlassButton icon={FolderOpen} disabled={!!busy} onClick={locate}>Choose ffmpeg.exe</GlassButton>
                    </div>
                    <p className="label mt-2">Install opens a console window and runs <code className="select-text">winget install Gyan.FFmpeg</code>. No restart needed.</p>
                  </div>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      <div className="mt-5 flex gap-2">
        <GlassButton icon={RefreshCw} disabled={!!busy} onClick={() => run("check", async () => {})}>{busy === "check" ? "Checking" : "Check again"}</GlassButton>
        <GlassButton variant="ghost" onClick={() => openSettings("Capture")}>Open settings</GlassButton>
      </div>
    </div>
  );
}
