import { open } from "@tauri-apps/plugin-dialog";
import { ClipboardCopy, FilePlus2, FolderOpen, Lock, Magnet, Plus, Redo2, Scissors, Trash2, Undo2, Upload, Volume2, VolumeX, X, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { GlassButton, Field, IconButton, GlassModal, GlassPanel, GlassBadge, GlassToggle, Slider, TextField } from "../../components/glass";
import { ago, clock, fileName } from "../../lib/format";
import { api, useEvent, type Job, type Preset, type ProjectSummary } from "../../lib/ipc";
import { attempt, copyExport, useApp } from "../../lib/store";
import { Preview, togglePlay } from "./Preview";
import { addMedia, newProject, openProject, saveNow, seek, useEditor, usePlay } from "./store";
import { durationMs } from "./timeline";
import { Tracks } from "./Tracks";

const PRESETS: { id: Preset; name: string; detail: string }[] = [
  { id: "discord10", name: "Discord 10 MB", detail: "Fits the limit without Nitro; the resolution adapts" },
  { id: "discord25", name: "Discord 25 MB", detail: "Resolution adapts to fit the limit" },
  { id: "high1080", name: "1080p60 High", detail: "Hardware encoding, good for uploads" },
  { id: "archive1440", name: "1440p60 Archive", detail: "Larger file, highest quality" },
];
const STATES: Record<Job["state"], { label: string; tone: "neutral" | "accent" | "good" | "bad" }> = {
  queued: { label: "Queued", tone: "neutral" }, running: { label: "Running", tone: "accent" }, done: { label: "Done", tone: "good" },
  failed: { label: "Failed", tone: "bad" }, cancelled: { label: "Cancelled", tone: "neutral" },
};

const splitHere = () => {
  const { selected, edit, history } = useEditor.getState();
  const at = usePlay.getState().ms;
  // Without a selection, cut whatever the playhead crosses on the lowest track.
  const id = selected ?? history.present.clips.find((c) => c.timelineStartMs < at && at < c.timelineStartMs + c.sourceOutMs - c.sourceInMs)?.id;
  if (id) edit({ type: "split", id, at: Math.round(at), newId: () => crypto.randomUUID() });
};
const removeSelected = (ripple: boolean) => {
  const { selected, edit } = useEditor.getState();
  if (selected) edit({ type: "remove", id: selected, ripple });
};

function useShortcuts() {
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      const el = e.target instanceof Element ? e.target : document.body;
      const key = e.key.toLowerCase();
      // Sliders keep focus after a drag but only need the arrow keys.
      if (el.closest("input:not([type=range]), textarea, select, dialog") || (el.matches("input") && key.startsWith("arrow"))) return;
      const { dispatch } = useEditor.getState();
      if (e.ctrlKey && key === "z") dispatch({ type: e.shiftKey ? "redo" : "undo" });
      else if (e.ctrlKey && key === "y") dispatch({ type: "redo" });
      else if (e.ctrlKey || e.altKey) return;
      else if (key === " ") togglePlay();
      else if (key === "s") splitHere();
      else if (key === "delete") removeSelected(e.shiftKey);
      else if (key === "arrowleft") seek(usePlay.getState().ms - (e.shiftKey ? 1000 : 1000 / 60));
      else if (key === "arrowright") seek(usePlay.getState().ms + (e.shiftKey ? 1000 : 1000 / 60));
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, []);
}

export default function EditorView() {
  const { history, name, selected, opened, dispatch, edit } = useEditor();
  const handoff = useApp((s) => s.handoff);
  const toast = useApp((s) => s.toast);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [zoom, setZoom] = useState(0);
  const [snapping, setSnapping] = useState(true);
  const [dialog, setDialog] = useState<"export" | "projects" | null>(null);
  const [preset, setPreset] = useState<Preset>("discord10");
  const [copyAfter, setCopyAfter] = useState(true);
  const [projects, setProjects] = useState<ProjectSummary[]>([]);
  const forDiscord = preset.startsWith("discord");
  useShortcuts();

  useEffect(() => {
    void attempt(api.editor.jobs()).then((j) => j && setJobs(j));
    return () => void (useEditor.getState().history.present.clips.length && saveNow());
  }, []);
  // First visit reopens the latest project; a clip sent from Snapback is then appended to it.
  useEffect(() => {
    void (async () => {
      if (!opened) {
        useEditor.setState({ opened: true });
        const latest = (await attempt(api.editor.projects()))?.[0];
        if (latest) await openProject(latest.id, latest.name);
      }
      const path = useApp.getState().handoff;
      if (path) {
        useApp.setState({ handoff: null });
        await addMedia(path);
      }
    })();
  }, [handoff, opened]);
  useEvent("export://update", (job) => {
    setJobs((list) => (list.some((j) => j.id === job.id) ? list.map((j) => (j.id === job.id ? job : j)) : [...list, job]));
    if (job.kind === "proxy" && job.state === "done" && job.sourcePath) dispatch({ type: "attachProxy", path: job.sourcePath, proxyPath: job.outPath });
  });

  const t = history.present;
  const total = durationMs(t);
  const clip = t.clips.find((c) => c.id === selected);
  const source = clip && t.sources.find((s) => s.id === clip.sourceId);
  const isVideo = clip && t.tracks.find((k) => k.id === clip.trackId)?.kind === "video";
  const scale = 0.02 * 1.6 ** zoom;

  const pick = async () => {
    const paths = await open({ multiple: true, filters: [{ name: "Video and audio", extensions: ["mp4", "mkv", "mov", "webm", "mp3", "wav", "m4a", "flac", "ogg"] }] });
    for (const p of paths ?? []) await addMedia(p);
  };
  const startExport = async () => {
    setDialog(null);
    const job = await attempt(api.editor.export(name, t, preset));
    if (!job) return;
    const copy = forDiscord && copyAfter;
    if (copy) useApp.setState((s) => ({ copyWhenDone: [...s.copyWhenDone, job.id] }));
    toast(copy ? "Exporting. It goes to the clipboard when it is done." : "Added to the export queue");
  };
  const showProjects = async () => {
    setProjects((await attempt(api.editor.projects())) ?? []);
    setDialog("projects");
  };

  return (
    <div className="flex h-full min-h-[520px] flex-col gap-3">
      <div className="flex min-h-0 flex-1 gap-3">
        <Preview />
        <div className="flex w-[264px] shrink-0 flex-col gap-3 overflow-auto">
          <GlassPanel>
            <Field label="Project"><TextField value={name} onCommit={(n) => n.trim() && useEditor.setState({ name: n.trim() })} /></Field>
            <div className="mt-2.5 flex gap-1.5">
              <GlassButton icon={Plus} onClick={pick} className="flex-1">Add media</GlassButton>
              <IconButton label="New project" icon={FilePlus2} onClick={newProject} />
              <IconButton label="Open project" icon={FolderOpen} onClick={showProjects} />
            </div>
            <GlassButton icon={Upload} variant="primary" disabled={!total} data-tour="export" className="mt-2 w-full" onClick={() => setDialog("export")}>Export</GlassButton>
          </GlassPanel>
          {clip && source && (
            <GlassPanel title="Clip">
              <p className="mb-3 truncate text-dim" title={source.path}>{fileName(source.path)}, {clock(clip.sourceOutMs - clip.sourceInMs)}</p>
              {!isVideo && <Slider key={clip.id} label="Volume" value={clip.volume} min={0} max={2} step={0.05} format={(v) => `${Math.round(v * 100)}%`} onCommit={(volume) => volume !== clip.volume && edit({ type: "patchClip", id: clip.id, patch: { volume } })} />}
              <div className="mt-2 flex gap-1.5">
                <IconButton label={clip.muted ? (isVideo ? "Show clip" : "Unmute clip") : isVideo ? "Hide clip" : "Mute clip"} icon={clip.muted ? VolumeX : Volume2} active={clip.muted} onClick={() => edit({ type: "patchClip", id: clip.id, patch: { muted: !clip.muted } })} />
                <IconButton label={clip.locked ? "Unlock clip" : "Lock clip"} icon={Lock} active={clip.locked} onClick={() => edit({ type: "patchClip", id: clip.id, patch: { locked: !clip.locked } })} />
                {isVideo && (source.proxyPath
                  ? <GlassBadge tone="good">Using proxy</GlassBadge>
                  : <GlassButton icon={Zap} onClick={() => attempt(api.editor.makeProxy(source.path, source.durationMs))}>Create proxy</GlassButton>)}
              </div>
            </GlassPanel>
          )}
          {jobs.length > 0 && (
            <GlassPanel title="Queue" actions={<GlassButton variant="ghost" onClick={async () => setJobs((await attempt(api.editor.clearJobs())) ?? jobs)}>Clear done</GlassButton>}>
              <ul className="grid gap-3">
                {[...jobs].reverse().map((j) => (
                  <li key={j.id}>
                    <div className="flex items-center gap-2">
                      <span className="flex-1 truncate" title={j.outPath}>{j.label}</span>
                      <GlassBadge tone={STATES[j.state].tone}>{j.state === "running" ? `${Math.round(j.progress * 100)}%` : STATES[j.state].label}</GlassBadge>
                      {(j.state === "running" || j.state === "queued") && <IconButton label="Cancel" icon={X} className="!h-6 !w-6" onClick={() => attempt(api.editor.cancel(j.id)).then((l) => l && setJobs(l))} />}
                    </div>
                    {j.state === "running" && <progress value={j.progress} className="mt-1 h-1 w-full accent-(--color-accent)" />}
                    {j.error && <p className="label text-bad select-text">{j.error}</p>}
                    {j.state === "done" && j.kind === "export" && (
                      <div className="mt-1.5 flex gap-1.5">
                        <GlassButton icon={ClipboardCopy} className="flex-1" title="Copy to Clipboard (Paste in Discord)" onClick={() => copyExport(j.id)}>Copy for Discord</GlassButton>
                        <IconButton label="Show in folder" icon={FolderOpen} onClick={() => attempt(api.editor.revealExport(j.id))} />
                      </div>
                    )}
                  </li>
                ))}
              </ul>
            </GlassPanel>
          )}
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-1">
        <IconButton label="Undo (Ctrl+Z)" icon={Undo2} disabled={!history.past.length} onClick={() => dispatch({ type: "undo" })} />
        <IconButton label="Redo (Ctrl+Y)" icon={Redo2} disabled={!history.future.length} onClick={() => dispatch({ type: "redo" })} />
        <GlassButton variant="ghost" icon={Scissors} title="S" disabled={!total} onClick={splitHere}>Split</GlassButton>
        <GlassButton variant="ghost" icon={Trash2} title="Delete" disabled={!clip} onClick={() => removeSelected(false)}>Delete</GlassButton>
        <GlassButton variant="ghost" title="Shift+Delete" disabled={!clip} onClick={() => removeSelected(true)}>Delete and close gap</GlassButton>
        <IconButton label="Snap to edges and playhead" icon={Magnet} active={snapping} onClick={() => setSnapping(!snapping)} />
        <div className="flex-1" />
        <label className="label flex items-center gap-2">Zoom<input type="range" min={-7} max={7} value={zoom} onChange={(e) => setZoom(+e.target.value)} className="w-32 accent-(--color-accent)" /></label>
      </div>
      <div className="grid max-h-[262px] shrink-0"><Tracks scale={scale} snapping={snapping} /></div>

      {dialog === "export" && (
        <GlassModal title={`Export ${name}`} onClose={() => setDialog(null)}>
          <div role="radiogroup" aria-label="Preset" className="grid gap-2">
            {PRESETS.map((p) => (
              <label key={p.id} className="glass flex items-center gap-3 px-3.5 py-2.5 has-checked:!border-accent">
                <input type="radio" name="preset" checked={preset === p.id} onChange={() => setPreset(p.id)} className="accent-(--color-accent)" />
                <span><span className="block font-semibold">{p.name}</span><span className="label">{p.detail}</span></span>
              </label>
            ))}
          </div>
          {forDiscord && <div className="mt-3"><GlassToggle label="Copy to Clipboard (Paste in Discord)" hint="As soon as the export is done. Then press Ctrl+V in a channel." checked={copyAfter} onChange={setCopyAfter} /></div>}
          <div className="mt-5 flex items-center justify-between"><span className="label">{clock(total)} long</span><GlassButton variant="primary" onClick={startExport}>Export</GlassButton></div>
        </GlassModal>
      )}
      {dialog === "projects" && (
        <GlassModal title="Open project" onClose={() => setDialog(null)}>
          {!projects.length && <p className="label">Projects save themselves here once you add media.</p>}
          <ul className="grid gap-1.5">
            {projects.map((p) => (
              <li key={p.id} className="flex items-center gap-1.5">
                <button type="button" className="control flex-1 !justify-between" onClick={() => { setDialog(null); void openProject(p.id, p.name); }}><span className="truncate">{p.name}</span><span className="label">{ago(p.updatedMs)}</span></button>
                <IconButton label={`Delete ${p.name}`} icon={Trash2} disabled={p.id === useEditor.getState().projectId} onClick={async () => { await attempt(api.editor.remove(p.id)); setProjects((await attempt(api.editor.projects())) ?? []); }} />
              </li>
            ))}
          </ul>
        </GlassModal>
      )}
    </div>
  );
}
