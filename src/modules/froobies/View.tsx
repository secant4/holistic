import { Check, ExternalLink, EyeOff, Gift, RefreshCw, Undo2 } from "lucide-react";
import { useEffect, useState } from "react";
import { GlassButton, cx, Empty, IconButton, LoadState, GlassBadge, Segmented, Select } from "../../components/glass";
import { ago } from "../../lib/format";
import { api, useEvent, type Deal, type Feed } from "../../lib/ipc";
import { attempt, usePick } from "../../lib/store";

const PLATFORMS = ["All", "PC", "Steam", "Epic", "GOG", "Console"];
const KINDS = ["All types", "Full Game", "DLC", "In-Game Loot"];
const SOURCES: Record<string, string> = { gamerpower: "GamerPower", epic: "Epic Games", cheapshark: "CheapShark" };

const ends = (ms: number) => {
  const h = (ms - Date.now()) / 3_600_000;
  return h < 48 ? `${Math.max(1, Math.round(h))} h left` : `${Math.round(h / 24)} days left`;
};

export default function FroobiesView() {
  const { search, policy, toast } = usePick("search", "policy", "toast");
  const [feed, setFeed] = useState<Feed>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [platform, setPlatform] = useState("All");
  const [kind, setKind] = useState("All types");
  const [price, setPrice] = useState<"free" | "deals">("free");
  const [hidden, setHidden] = useState(false);

  const load = () => api.froobies.list().then((f) => { setFeed(f); setError(undefined); }, (e) => setError(String(e)));
  useEffect(() => void load(), []);
  useEvent("froobies://changed", load);
  useEvent("froobies://refreshing", setBusy);

  const mark = async (d: Deal, status: Deal["status"]) => {
    setFeed((f) => f && { ...f, items: f.items.map((i) => (i.key === d.key ? { ...i, status } : i)) });
    if ((await attempt(api.froobies.setStatus(d.key, status).then(() => true))) !== true) void load();
  };
  const refresh = async () => {
    const wait = Math.max(0, ...(feed?.sources.map((s) => s.nextAllowedMs - Date.now()) ?? []));
    if (feed?.sources.length && feed.sources.every((s) => s.nextAllowedMs > Date.now())) {
      return toast(`Sources were just checked. Try again in ${Math.ceil(wait / 60000)} min.`);
    }
    await attempt(api.froobies.refresh());
  };

  const text = search.toLowerCase();
  const items = (feed?.items ?? [])
    .filter((d) => (d.price === 0) === (price === "free") && (d.status === "new") !== hidden)
    .filter((d) => platform === "All" || d.platform === platform || d.store === platform)
    .filter((d) => kind === "All types" || d.kind === kind)
    .filter((d) => d.title.toLowerCase().includes(text))
    .sort((a, b) => (price === "free" ? (a.endsMs ?? Infinity) - (b.endsMs ?? Infinity) || b.normalPrice - a.normalPrice : a.price / a.normalPrice - b.price / b.normalPrice));
  const problems = feed?.sources.filter((s) => s.error) ?? [];
  const last = Math.max(0, ...(feed?.sources.map((s) => s.lastSuccessMs ?? 0) ?? []));

  if (!feed) return <LoadState error={error} retry={load} />;
  const seeded = feed.items.some((d) => d.sources.includes("seed"));

  return (
    <div className="flex min-h-full flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2.5">
        <Segmented label="Price" value={price} onChange={setPrice} options={[{ value: "free", label: "Free" }, { value: "deals", label: "Deals" }]} />
        <Segmented label="Platform" value={platform} onChange={setPlatform} options={PLATFORMS.map((p) => ({ value: p, label: p }))} />
        <div className="w-32"><Select aria-label="Type" value={kind} onChange={setKind} options={KINDS.map((k) => ({ value: k, label: k }))} /></div>
        <GlassButton variant="ghost" icon={EyeOff} aria-pressed={hidden} className={cx(hidden && "text-accent")} onClick={() => setHidden(!hidden)}>Claimed and hidden</GlassButton>
        <div className="flex-1" />
        <span className="label">Checked {ago(last)}{policy?.froobiesPollMinutes ? `, every ${policy.froobiesPollMinutes} min` : ", manual only"}</span>
        <IconButton label="Check now" icon={RefreshCw} disabled={busy} className={cx(busy && "[&_svg]:animate-spin")} onClick={refresh} />
      </div>
      {problems.length > 0 && (
        <p className="text-warn">
          {problems.map((s) => SOURCES[s.id] ?? s.id).join(" and ")} could not be reached, so {seeded ? "a built-in list of always-free games is shown" : "saved offers are shown"}. Next try after {new Date(Math.min(...problems.map((s) => s.nextAllowedMs))).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}.
        </p>
      )}
      {items.length === 0 ? (
        <div className="flex-1">
          <Empty icon={Gift} title={busy ? "Checking sources" : hidden ? "Nothing claimed or hidden" : "No offers match"}>
            {!busy && !hidden && "Change the filters, or check the sources again."}
          </Empty>
        </div>
      ) : (
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(232px,1fr))] gap-3">
          {items.map((d) => (
            <li key={d.key} className="glass flex flex-col overflow-hidden">
              {d.image
                ? <img src={d.image} alt="" loading="lazy" decoding="async" className="aspect-[2/1] w-full bg-(--well) object-cover" />
                : <div className="flex aspect-[2/1] items-center justify-center bg-(--well)"><Gift className="text-faint" aria-hidden /></div>}
              <div className="flex flex-1 flex-col gap-2 p-3">
                <div className="line-clamp-2 font-semibold" title={d.title}>{d.title}</div>
                <div className="flex flex-wrap gap-1">
                  <GlassBadge>{d.store === "Other" ? d.platform : d.store}</GlassBadge>
                  {d.kind !== "Full Game" && <GlassBadge>{d.kind}</GlassBadge>}
                  {d.endsMs && <GlassBadge tone={d.endsMs - Date.now() < 172_800_000 ? "warn" : "neutral"}>{ends(d.endsMs)}</GlassBadge>}
                </div>
                <div className="mt-auto flex items-center gap-1 pt-1">
                  <span className="flex-1">
                    <span className="font-semibold text-good">{d.price === 0 ? "Free" : `$${d.price.toFixed(2)}`}</span>
                    {d.normalPrice > d.price && <s className="label ml-1.5">${d.normalPrice.toFixed(2)}</s>}
                  </span>
                  {d.status === "new" ? (
                    <>
                      <IconButton label="Mark as claimed" icon={Check} onClick={() => mark(d, "claimed")} />
                      <IconButton label="Hide" icon={EyeOff} onClick={() => mark(d, "dismissed")} />
                    </>
                  ) : (
                    <>
                      <GlassBadge tone={d.status === "claimed" ? "good" : "neutral"}>{d.status === "claimed" ? "Claimed" : "Hidden"}</GlassBadge>
                      <IconButton label="Put back" icon={Undo2} onClick={() => mark(d, "new")} />
                    </>
                  )}
                  <IconButton label="Open in browser" icon={ExternalLink} onClick={() => attempt(api.froobies.open(d.key))} />
                </div>
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
