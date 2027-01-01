import { Check, ClipboardCopy, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { cx, GlassBadge, GlassButton, IconButton } from "../components/glass";
import { useEscape } from "../lib/escape";
import { usePick } from "../lib/store";
import { OriginBadge } from "../modules/snapback/OriginBadge";
import { place, stepsFor, type Box } from "./tour";

const same = (a: Box | null, b: Box) => !!a && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

/** Follows the marked element. `undefined` while the page is still loading, null if there is nothing to mark. */
function useTarget(name: string | undefined, step: number): { box: Box | null | undefined; el: Element | null } {
  const [found, setFound] = useState<{ step: number; box: Box | null; el: Element | null }>();
  useEffect(() => {
    if (!name) return setFound({ step, box: null, el: null });
    let el: Element | null = null;
    const measure = () => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      const box = { x: r.x, y: r.y, w: r.width, h: r.height };
      setFound((f) => (f?.step === step && same(f.box, box) ? f : { step, box, el }));
    };
    const size = new ResizeObserver(measure);
    const look = () => {
      el = document.querySelector(`[data-tour="${name}"]`);
      if (!el) return;
      page.disconnect();
      el.scrollIntoView({ block: "nearest" });
      size.observe(el);
      size.observe(document.documentElement);
      measure();
    };
    const page = new MutationObserver(look);
    page.observe(document.body, { childList: true, subtree: true });
    look();
    // A page that cannot load must not leave the tour without its card.
    const late = setTimeout(() => !el && setFound({ step, box: null, el: null }), 1500);
    const moved = ["scroll", "animationend", "transitionend"] as const;
    moved.forEach((e) => document.addEventListener(e, measure, true));
    return () => {
      clearTimeout(late);
      page.disconnect();
      size.disconnect();
      moved.forEach((e) => document.removeEventListener(e, measure, true));
    };
  }, [name, step]);
  return found?.step === step ? found : { box: undefined, el: null };
}

const Origins = () => (
  <div className="flex flex-wrap gap-2">
    <OriginBadge clip={{ sourceKind: "game", gameName: "Deadlock" }} solid />
    <OriginBadge clip={{ sourceKind: "game", gameName: "Terraria" }} solid />
    <OriginBadge clip={{ sourceKind: "desktop", gameName: "" }} solid />
    <OriginBadge clip={{ sourceKind: "browser", gameName: "" }} solid />
  </div>
);

const Key = ({ children }: { children: string }) => <kbd className="rounded-[6px] border border-(--hairline) bg-(--well) px-1.5 py-0.5 font-sans text-[11px] text-ink">{children}</kbd>;

/** Plays through an export without making one. */
function DiscordPractice({ onDone }: { onDone: () => void }) {
  const [state, setState] = useState<"ready" | "busy" | "copied">("ready");
  useEffect(() => {
    if (state !== "busy") return;
    const timer = setTimeout(() => { setState("copied"); onDone(); }, 900);
    return () => clearTimeout(timer);
  }, [state]);
  return (
    <div className="grid gap-2.5 rounded-[10px] border border-(--hairline) bg-(--well) p-3">
      <div className="flex items-center justify-between gap-2"><span className="font-semibold">Discord 10 MB</span><span className="label">Copy to Clipboard: on</span></div>
      {state === "copied"
        ? <p role="status" className="enter flex flex-wrap items-center gap-1.5"><ClipboardCopy size={14} className="text-good" aria-hidden />Copied. In a channel, press <Key>Ctrl</Key><Key>V</Key></p>
        : <GlassButton disabled={state === "busy"} onClick={() => setState("busy")}>{state === "busy" ? "Exporting" : "Practice export"}</GlassButton>}
    </div>
  );
}

const Badges = () => <div className="flex flex-wrap gap-2"><GlassBadge tone="good">Direct HID (No OEM App)</GlassBadge><GlassBadge tone="good">Windows/BLE</GlassBadge><GlassBadge tone="warn">Not exposed by Windows</GlassBadge></div>;

/** Walks through the real pages. Only loaded while it runs. */
export function Tour() {
  const { settings, setView, endTour } = usePick("settings", "setView", "endTour");
  const [steps] = useState(() => stepsFor(settings!.modules));
  const [at, setAt] = useState(0);
  const [done, setDone] = useState(false);
  const step = steps[at]!;
  const last = at === steps.length - 1;
  const { box, el } = useTarget(step.target, at);
  const card = useRef<HTMLDivElement>(null);
  const [spot, setSpot] = useState<{ x: number; y: number }>();
  useEscape(endTour);

  const go = (to: number) => {
    const next = steps[to];
    if (!next) return to > 0 && endTour();
    setDone(false);
    setSpot(undefined);
    setAt(to);
    if (next.view !== step.view) setView(next.view);
  };
  const [size, setSize] = useState(0);
  useEffect(() => {
    const resized = () => setSize((n) => n + 1);
    window.addEventListener("resize", resized);
    return () => window.removeEventListener("resize", resized);
  }, []);
  useLayoutEffect(() => {
    if (box === undefined || !card.current) return;
    setSpot(place(box, { w: card.current.offsetWidth, h: card.current.offsetHeight }, { w: innerWidth, h: innerHeight }));
  }, [box, done, size]);
  const shown = !!spot;
  useEffect(() => {
    if (shown) card.current?.querySelector<HTMLElement>("[data-next]")?.focus();
  }, [shown, at]);
  useEffect(() => {
    if (!el || !step.task) return;
    const act = () => setDone(true);
    el.addEventListener("click", act);
    return () => el.removeEventListener("click", act);
  }, [el, step]);

  const keys = (e: KeyboardEvent) => {
    if (e.key === "Escape") return;
    // The page below has shortcuts of its own.
    e.stopPropagation();
    if (e.key === "ArrowRight") go(at + 1);
    else if (e.key === "ArrowLeft" && at > 0) go(at - 1);
    else if (e.key === "Tab" && !step.task) {
      const all = [...card.current!.querySelectorAll<HTMLElement>("button:not(:disabled)")];
      const edge = e.shiftKey ? all[0] : all.at(-1);
      if (document.activeElement !== edge) return;
      (e.shiftKey ? all.at(-1) : all[0])?.focus();
    } else return;
    e.preventDefault();
  };

  const ring = box && { x: box.x - 6, y: box.y - 6, w: box.w + 12, h: box.h + 12 };
  const block = (style: React.CSSProperties, key: string) => <div key={key} className="pointer-events-auto fixed" style={style} onPointerDown={(e) => e.preventDefault()} />;
  return (
    <div className="pointer-events-none fixed inset-0 z-55" data-tour-open>
      {ring
        ? <div key={at} aria-hidden className="tour-ring" style={{ left: ring.x, top: ring.y, width: ring.w, height: ring.h }} />
        : <div aria-hidden className="tour-dim" />}
      {/* Everything but the part to try is out of reach. */}
      {ring && step.task
        ? [
            block({ left: 0, top: 0, right: 0, height: Math.max(0, ring.y) }, "t"), block({ left: 0, top: ring.y + ring.h, right: 0, bottom: 0 }, "b"),
            block({ left: 0, top: ring.y, width: Math.max(0, ring.x), height: ring.h }, "l"), block({ left: ring.x + ring.w, top: ring.y, right: 0, height: ring.h }, "r"),
          ]
        : block({ inset: 0 }, "all")}
      <div className="absolute w-[340px]" ref={card} style={spot ? { left: spot.x, top: spot.y } : { left: 0, top: 0, visibility: "hidden" }}>
        <div key={`${at}${shown}`} role="dialog" aria-label={`Guided tour: ${step.title}`} onKeyDown={keys} className="glass-float enter pointer-events-auto grid gap-3 p-4">
          <header className="flex items-start justify-between gap-3">
            <h2 className="pt-1 text-[15px] leading-tight font-semibold">{step.title}</h2>
            <IconButton label="End the tour (Esc)" icon={X} className="!-mt-1 !-mr-1" onClick={endTour} />
          </header>
          <p className="text-dim">{step.text}</p>
          {step.extra === "origins" && <Origins />}
          {step.extra === "battery" && <Badges />}
          {step.extra === "discord" && <DiscordPractice onDone={() => setDone(true)} />}
          {step.task && <p className={cx("flex items-center gap-2 text-[12px]", done ? "text-good" : "text-accent")}>{done && <Check size={14} aria-hidden />}{done ? "Done" : step.task}</p>}
          <footer className="flex items-center justify-between pt-1">
            <span className="label tabular-nums">{at + 1} of {steps.length}</span>
            <span className="flex gap-2">
              {at > 0 && <GlassButton variant="ghost" onClick={() => go(at - 1)}>Back</GlassButton>}
              <GlassButton variant="primary" data-next onClick={() => go(at + 1)}>{last ? "Finish" : "Next"}</GlassButton>
            </span>
          </footer>
        </div>
      </div>
    </div>
  );
}
