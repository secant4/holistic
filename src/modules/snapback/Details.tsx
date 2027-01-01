import { Archive, Clapperboard, FolderOpen, Scissors, Trash2, X } from "lucide-react";
import { useRef, useState } from "react";
import { GlassButton, IconButton, Field, Segmented, TextField } from "../../components/glass";
import { bytes, preciseClock } from "../../lib/format";
import { api, fileUrl, type Clip, type ClipPatch } from "../../lib/ipc";
import { useEscape } from "../../lib/escape";
import { attempt, useApp, usePick } from "../../lib/store";
import { Stars } from "./Stars";

export function Details({ clip, games, onChange, onClose }: { clip: Clip; games: string[]; onChange: (c?: Clip) => void; onClose: () => void }) {
  const { toast, sendToEditor, settings } = usePick("toast", "sendToEditor", "settings");
  const video = useRef<HTMLVideoElement>(null);
  const [range, setRange] = useState<[number, number | null]>([0, null]);
  const [broken, setBroken] = useState(false);
  const [busy, setBusy] = useState(false);
  const trimming = useApp((s) => s.trims[clip.id]);
  const end = range[1] ?? clip.durationMs ?? 0;
  const trimmed = range[0] > 0 || range[1] !== null;

  const patch = (p: ClipPatch) => attempt(api.snapback.update(clip.id, p)).then((c) => c && onChange(c));
  const now = () => Math.round((video.current?.currentTime ?? 0) * 1000);
  /** The player holds the file open, which would block renaming or moving it on Windows. */
  const withFileFree = async <T,>(work: () => Promise<T>) => {
    const v = video.current;
    v?.removeAttribute("src");
    v?.load();
    setBusy(true);
    const result = await attempt(work());
    setBusy(false);
    if (v && video.current === v) v.src = fileUrl(clip.path);
    return result;
  };
  const facts = [
    clip.width && `${clip.width}×${clip.height}`, clip.fps && `${Math.round(clip.fps)} fps`, clip.codec?.toUpperCase(),
    bytes(clip.sizeBytes), `${clip.audioStreams} audio ${clip.audioStreams === 1 ? "track" : "tracks"}`,
  ].filter(Boolean);

  useEscape(onClose);
  return (
    <aside aria-label="Clip details" className="glass-float drawer flex w-[340px] shrink-0 flex-col gap-3.5 overflow-auto p-4">
      <div className="flex items-center gap-2">
        <div className="flex-1"><TextField key={clip.name} aria-label="File name" value={clip.name} onCommit={async (name) => { const c = name.trim() && (await withFileFree(() => api.snapback.rename(clip.id, name))); if (c) onChange(c); }} /></div>
        <IconButton label="Close" icon={X} onClick={onClose} />
      </div>
      {clip.missing
        ? <p className="text-warn">This file is missing. It may have been moved, or its drive is unplugged.</p>
        : <video ref={video} src={fileUrl(clip.path)} controls preload="metadata" onError={() => video.current?.src && setBroken(true)} className="aspect-video w-full rounded-[10px] bg-black" />}
      {broken && !clip.missing && <p className="label">This codec cannot be previewed here. The editor can make a proxy.</p>}
      <p className="label">{facts.join(", ")}<br />{new Date(clip.createdMs).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })}</p>
      <GlassButton variant="primary" icon={Clapperboard} disabled={clip.missing} onClick={() => sendToEditor(clip.path)}>Send to Editor</GlassButton>

      {!clip.missing && !!clip.durationMs && (
        <div className="grid gap-2">
          <div className="flex items-center gap-1.5">
            <GlassButton onClick={() => setRange([Math.min(now(), end - 100), range[1]])}>Set start</GlassButton>
            <GlassButton onClick={() => setRange([range[0], Math.max(now(), range[0] + 100)])}>Set end</GlassButton>
            <span className="label flex-1 text-right tabular-nums">{preciseClock(range[0])} to {preciseClock(end)}</span>
          </div>
          <GlassButton icon={Scissors} disabled={!trimmed || busy || trimming !== undefined} title="Saves a new file without re-encoding. The start may land slightly early." onClick={() => attempt(api.snapback.quickTrim(clip.id, range[0], end))}>{trimming === undefined ? "Save trimmed copy" : `Trimming ${Math.round(trimming * 100)}%`}</GlassButton>
          {trimming !== undefined && <progress aria-label="Trim progress" value={trimming} className="h-1 w-full accent-(--color-accent)" />}
        </div>
      )}

      <div className="flex items-center justify-between"><span className="label">Rating</span><Stars value={clip.rating} onChange={(rating) => patch({ rating })} /></div>
      <div className="flex items-center justify-between">
        <span className="label">From</span>
        <Segmented label="From" value={clip.sourceKind} onChange={(sourceKind) => patch({ sourceKind })} options={[{ value: "game", label: "Game" }, { value: "desktop", label: "Desktop" }, { value: "browser", label: "Browser" }]} />
      </div>
      <Field label="Game">
        <TextField value={clip.gameName} placeholder="Uncategorized" onCommit={(gameName) => patch(gameName.trim() ? { gameName, sourceKind: "game" } : { gameName })} />
      </Field>
      {games.length > 0 && !clip.gameName && <div className="-mt-2 flex flex-wrap gap-1">{games.slice(0, 5).map((g) => <button key={g} type="button" className="label rounded-full border border-(--hairline) px-2 hover:text-ink" onClick={() => patch({ gameName: g, sourceKind: "game" })}>{g}</button>)}</div>}
      <div>
        <span className="label mb-1 block">Tags</span>
        <div className="flex flex-wrap items-center gap-1.5">
          {clip.tags.map((t) => <span key={t} className="control !h-6 !rounded-full !px-2 text-[12px]">{t}<button type="button" aria-label={`Remove tag ${t}`} onClick={() => patch({ tags: clip.tags.filter((x) => x !== t) })}><X size={11} /></button></span>)}
          <div className="w-28"><TextField value="" clear placeholder="Add tag" aria-label="Add tag" onCommit={(t) => t.trim() && patch({ tags: [...clip.tags, t.trim()] })} /></div>
        </div>
      </div>
      <Field label="Notes"><textarea key={clip.notes} className="field" rows={2} defaultValue={clip.notes} onBlur={(e) => e.target.value !== clip.notes && patch({ notes: e.target.value })} /></Field>

      <div className="flex flex-wrap gap-1.5">
        <GlassButton icon={FolderOpen} disabled={clip.missing} onClick={() => attempt(api.snapback.reveal(clip.id))}>Show in folder</GlassButton>
        <GlassButton icon={Archive} disabled={clip.missing || busy} title={settings!.paths.archive || "Choose an archive folder in Settings"} onClick={async () => { const c = await withFileFree(() => api.snapback.archive(clip.id)); if (c) { onChange(c); toast("Moved to the archive folder"); } }}>Archive</GlassButton>
        <GlassButton icon={Trash2} variant="danger" disabled={busy} onClick={async () => { if ((await withFileFree(() => api.snapback.remove(clip.id).then(() => true))) === true) { toast(clip.missing ? "Removed from the library" : "Moved to the Recycle Bin"); onChange(); } }}>{clip.missing ? "Remove" : "Delete"}</GlassButton>
      </div>
    </aside>
  );
}
