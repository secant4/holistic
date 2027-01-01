import { BookmarkPlus, Copy, Film, LayoutGrid, List, FolderCog, Heart, RefreshCw, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { GlassButton, cx, Empty, IconButton, LoadState, GlassModal, Segmented, Select, TextField, GlassToggle } from "../../components/glass";
import { bytes, clock } from "../../lib/format";
import { api, fileUrl, useEvent, type Clip, type WatchDir } from "../../lib/ipc";
import { attempt, useApp, usePick } from "../../lib/store";
import { open } from "@tauri-apps/plugin-dialog";
import { Details } from "./Details";
import { filterClips, isKind, noFilter, type ClipFilter, type Kind, type SmartFilter, type Sort } from "./filter";
import { OriginBadge, originStyle } from "./OriginBadge";
import { Stars } from "./Stars";
import { usePaged, whenNear } from "./usePaged";

const SORTS: { value: Sort; label: string }[] = [
  { value: "newest", label: "Newest" }, { value: "oldest", label: "Oldest" }, { value: "longest", label: "Longest" },
  { value: "largest", label: "Largest" }, { value: "rating", label: "Top rated" }, { value: "name", label: "Name" },
];

const KINDS: { value: Kind; label: string }[] = [{ value: "all", label: "All" }, { value: "game", label: "Games" }, { value: "desktop", label: "Desktop" }];

/** Asks for a thumbnail only once the card scrolls into view. */
function Thumb({ clip }: { clip: Clip }) {
  const ref = useRef<HTMLDivElement>(null);
  const [url, setUrl] = useState<string>();
  const allowed = useApp((s) => s.policy?.thumbnails);
  useEffect(() => {
    let live = true;
    const stop = whenNear(ref.current!, "200px", () => {
      stop();
      api.snapback.thumb(clip.id).then((p) => live && p && setUrl(fileUrl(p)), () => {});
    });
    return () => {
      live = false;
      stop();
    };
  }, [clip.id, clip.partialHash, allowed]);
  return (
    <div ref={ref} className="flex aspect-video items-center justify-center bg-(--well)">
      {url ? <img src={url} alt="" loading="lazy" decoding="async" className="h-full w-full object-cover" /> : <Film className="text-faint" aria-hidden />}
    </div>
  );
}

type Patch = (c: Clip, p: Partial<Clip>) => void;
const faded = "opacity-0 group-hover:opacity-100 group-has-[:focus-visible]:opacity-100";

/** Draws again only when its own clip changes, however long the list is. */
const Card = memo(function Card({ clip: c, selected, onSelect, patch }: { clip: Clip; selected: boolean; onSelect: (id: number) => void; patch: Patch }) {
  return (
    <li
      style={originStyle(c)}
      className={cx("glass group relative overflow-hidden [contain-intrinsic-size:220px_182px] [content-visibility:auto]", c.sourceKind === "game" && "origin origin-card", selected && "!border-accent", c.missing && "opacity-55")}
    >
      <button type="button" aria-label={`Open ${c.name}`} onClick={() => onSelect(c.id)} onDoubleClick={() => !c.missing && useApp.getState().sendToEditor(c.path)} className="block w-full text-left">
        <div className="relative">
          <Thumb clip={c} />
          <span className="absolute top-2 right-10 left-2 flex"><OriginBadge clip={c} solid /></span>
          {c.durationMs !== null && <span className="absolute right-2 bottom-2 rounded-md bg-black/72 px-1.5 text-[11px] text-white tabular-nums">{clock(c.durationMs)}</span>}
        </div>
        <div className="px-3 pt-2 pb-2.5">
          <div className="truncate font-semibold" title={c.name}>{c.name}</div>
          <div className="label moves h-5 truncate leading-5 group-hover:opacity-0 group-has-[:focus-visible]:opacity-0">{c.rating > 0 && <span className="mr-1.5 text-warn" aria-label={`Rated ${c.rating} of 5`}>{"★".repeat(c.rating)}</span>}{c.missing ? "File missing" : [new Date(c.createdMs).toLocaleDateString(), c.height && `${c.height}p`, bytes(c.sizeBytes), c.tags[0]].filter(Boolean).join(", ")}</div>
        </div>
      </button>
      <span className={cx("moves absolute bottom-2 left-2.5", faded)}><Stars value={c.rating} onChange={(rating) => patch(c, { rating })} /></span>
      <button type="button" aria-label="Favorite" aria-pressed={c.favorite} onClick={() => patch(c, { favorite: !c.favorite })} className={cx("moves absolute top-2 right-2 flex size-[22px] items-center justify-center rounded-[7px] bg-black/72", c.favorite ? "text-[#ff8d8d]" : cx("text-white", faded))}><Heart size={13} fill={c.favorite ? "currentColor" : "none"} /></button>
    </li>
  );
});

const Row = memo(function Row({ clip: c, selected, onSelect, patch }: { clip: Clip; selected: boolean; onSelect: (id: number) => void; patch: Patch }) {
  return (
    <tr className={cx("border-t border-(--line) hover:bg-(--hover)", selected && "bg-(--glass-2)", c.missing && "opacity-55")} onClick={() => onSelect(c.id)}>
      <td className="max-w-64 truncate px-3 py-1.5"><button type="button" title={c.name} onClick={() => onSelect(c.id)}>{c.favorite && <Heart size={12} fill="currentColor" className="mr-1.5 inline text-bad" aria-label="Favorite" />}{c.name}</button></td>
      <td className="max-w-40 px-3"><OriginBadge clip={c} /></td>
      <td className="max-w-36 truncate px-3">{c.tags.join(", ")}</td>
      <td className="px-3" onClick={(e) => e.stopPropagation()}><Stars value={c.rating} onChange={(rating) => patch(c, { rating })} /></td>
      <td className="px-3">{c.durationMs !== null && clock(c.durationMs)}</td>
      <td className="px-3">{c.missing ? "Missing" : c.height && `${c.height}p${c.fps ? Math.round(c.fps) : ""}`}</td>
      <td className="px-3">{bytes(c.sizeBytes)}</td>
      <td className="px-3">{new Date(c.createdMs).toLocaleDateString()}</td>
    </tr>
  );
});

export default function SnapbackView() {
  const { search, toast, setView, settings } = usePick("search", "toast", "setView", "settings");
  const [clips, setClips] = useState<Clip[]>();
  const [error, setError] = useState<string>();
  const [layout, setLayout] = useState(() => localStorage.getItem("snapback.layout") === "list" ? "list" : "grid");
  const [scanning, setScanning] = useState(false);
  const [filter, setFilter] = useState<ClipFilter>(noFilter);
  const [saved, setSaved] = useState<SmartFilter[]>([]);
  const [selected, setSelected] = useState<number>();
  const [dirs, setDirs] = useState<WatchDir[]>();

  const load = () => api.snapback.list().then((c) => { setClips(c); setError(undefined); }, (e) => setError(String(e)));
  useEffect(() => {
    void load();
    void attempt(api.snapback.filters()).then((f) => f && setSaved(f));
  }, []);
  useEvent("snapback://changed", load);
  useEvent("snapback://scanning", setScanning);

  const set = (p: Partial<ClipFilter>) => setFilter((f) => ({ ...f, ...p }));
  const full = useMemo(() => ({ ...filter, text: search || filter.text }), [filter, search]);
  const shown = useMemo(() => filterClips(clips ?? [], full), [clips, full]);
  const games = useMemo(() => [...new Set((clips ?? []).map((c) => c.gameName).filter(Boolean))].sort(), [clips]);
  const tags = useMemo(() => [...new Set((clips ?? []).flatMap((c) => c.tags))].sort(), [clips]);
  const current = clips?.find((c) => c.id === selected);
  const filtering = JSON.stringify({ ...full, sort: "" }) !== JSON.stringify({ ...noFilter, sort: "" });

  const counts = useMemo(() => KINDS.map((k) => ({ value: k.value, label: `${k.label} ${(clips ?? []).filter((c) => isKind(c.sourceKind, k.value)).length}` })), [clips]);
  const { items, more, rest } = usePaged(shown, layout + JSON.stringify(full));

  const replace = useCallback((c: Clip) => setClips((l) => l?.map((x) => (x.id === c.id ? c : x))), []);
  const patch = useCallback<Patch>((c, p) => void attempt(api.snapback.update(c.id, p)).then((n) => n && replace(n)), [replace]);
  const storeFilters = (list: SmartFilter[]) => {
    setSaved(list);
    void attempt(api.snapback.saveFilters(list));
  };
  const saveFilter = (name: string) => {
    if (!name.trim()) return;
    storeFilters([...saved.filter((s) => s.name !== name.trim()), { name: name.trim(), filter: full }]);
    toast(`Saved filter ${name.trim()}`);
  };
  const addDir = async () => {
    const path = await open({ directory: true });
    const list = path && (await attempt(api.snapback.addDir(path)));
    if (list) setDirs(list);
  };

  const toggleLayout = () => {
    const next = layout === "grid" ? "list" : "grid";
    localStorage.setItem("snapback.layout", next);
    setLayout(next);
  };
  if (!clips) return <LoadState error={error} retry={load} />;

  return (
    <div className="flex h-full gap-3">
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <div data-tour="kinds"><Segmented label="Kind of clip" value={filter.kind} onChange={(kind) => set({ kind })} options={counts} /></div>
          <IconButton label="Favorites only" icon={Heart} active={filter.favorites} onClick={() => set({ favorites: !filter.favorites })} />
          <IconButton label="Duplicates only" icon={Copy} active={filter.duplicates} onClick={() => set({ duplicates: !filter.duplicates })} />
          <Stars value={filter.minRating} onChange={(minRating) => set({ minRating })} />
          {games.length > 0 && <div className="w-36"><Select aria-label="Game" value={filter.game} onChange={(game) => set({ game })} options={[{ value: "", label: "All games" }, ...games.map((g) => ({ value: g, label: g }))]} /></div>}
          {tags.length > 0 && <div className="w-32"><Select aria-label="Tag" value="" onChange={(t) => t && !filter.tags.includes(t) && set({ tags: [...filter.tags, t] })} options={[{ value: "", label: "Add tag" }, ...tags.map((t) => ({ value: t, label: t }))]} /></div>}
          {filter.tags.map((t) => <GlassButton key={t} className="!h-6 !rounded-full !px-2" onClick={() => set({ tags: filter.tags.filter((x) => x !== t) })}>{t}<X size={11} /></GlassButton>)}
          {filtering && <GlassButton variant="ghost" onClick={() => { setFilter({ ...noFilter, sort: filter.sort }); useApp.setState({ search: "" }); }}>Clear</GlassButton>}
          <div className="flex-1" />
          <span className="label">{shown.length} {shown.length === 1 ? "clip" : "clips"}, {bytes(shown.reduce((n, c) => n + c.sizeBytes, 0))}</span>
          <div className="w-28"><Select aria-label="Sort" value={filter.sort} onChange={(sort) => set({ sort })} options={SORTS} /></div>
          <IconButton label={layout === "grid" ? "Show as list" : "Show as grid"} icon={layout === "grid" ? List : LayoutGrid} onClick={toggleLayout} />
          <IconButton label="Library folders" icon={FolderCog} onClick={async () => setDirs(await attempt(api.snapback.dirs()))} />
          <IconButton label="Scan folders again" icon={RefreshCw} disabled={scanning} className={cx(scanning && "[&_svg]:animate-spin")} onClick={() => attempt(api.snapback.rescan())} />
        </div>
        {(saved.length > 0 || filtering) && (
          <div className="flex flex-wrap items-center gap-1.5">
            {saved.map((s) => (
              <span key={s.name} className="control !h-7 !rounded-full !pr-2">
                <button type="button" onClick={() => { setFilter({ ...noFilter, ...s.filter }); useApp.setState({ search: "" }); }}>{s.name}</button>
                <button type="button" aria-label={`Delete filter ${s.name}`} className="text-faint hover:text-ink" onClick={() => storeFilters(saved.filter((x) => x !== s))}><X size={12} /></button>
              </span>
            ))}
            {filtering && <div className="flex w-52 items-center gap-1.5"><BookmarkPlus size={15} className="shrink-0 text-faint" aria-hidden /><TextField value="" clear placeholder="Save this filter as" aria-label="Save this filter as" onCommit={saveFilter} /></div>}
          </div>
        )}
        {shown.length === 0 ? (
          <div className="flex-1">
            {filtering
              ? <Empty icon={Film} title="No clips match">Clear the filters to see the whole library.</Empty>
              : <Empty icon={Film} title="No clips yet">Record something, or add a folder that already has videos.
                  <div className="flex gap-2"><GlassButton variant="primary" onClick={addDir}>Add folder</GlassButton>{settings!.modules.capture && <GlassButton onClick={() => setView("capture")}>Open Capture</GlassButton>}</div>
                </Empty>}
          </div>
        ) : layout === "list" ? (
          <div className="glass flex-1 overflow-auto">
            <table className="w-full text-left tabular-nums">
              <thead className="label"><tr>{["Name", "From", "Tags", "Rating", "Length", "Video", "Size", "Date"].map((h) => <th key={h} className="px-3 py-2 font-normal">{h}</th>)}</tr></thead>
              <tbody>
                {items.map((c) => <Row key={c.id} clip={c} selected={c.id === selected} onSelect={setSelected} patch={patch} />)}
              </tbody>
            </table>
            {rest > 0 && <div ref={more} className="h-px" />}
          </div>
        ) : (
          <div className="min-h-0 flex-1 overflow-auto">
            <ul className="grid auto-rows-min grid-cols-[repeat(auto-fill,minmax(216px,1fr))] gap-3 pb-1">
              {items.map((c) => <Card key={c.id} clip={c} selected={c.id === selected} onSelect={setSelected} patch={patch} />)}
            </ul>
            {rest > 0 && <div ref={more} className="h-px" />}
          </div>
        )}
      </div>
      {current && <Details key={current.id} clip={current} games={games} onClose={() => setSelected(undefined)} onChange={(c) => { if (c) replace(c); else { setSelected(undefined); void load(); } }} />}
      {dirs && (
        <GlassModal title="Library folders" onClose={() => setDirs(undefined)}>
          {dirs.map((d) => <GlassToggle key={d.id} label={d.path} checked={d.enabled} onChange={async (on) => { const l = await attempt(api.snapback.toggleDir(d.id, on)); if (l) setDirs(l); }} />)}
          <p className="label mt-2">Turning a folder off stops scanning it. Clips already listed stay.</p>
          <GlassButton className="mt-4" onClick={addDir}>Add folder</GlassButton>
        </GlassModal>
      )}
    </div>
  );
}
