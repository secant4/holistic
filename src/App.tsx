import { Check, X } from "lucide-react";
import { Component, lazy, Suspense, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { syncSound } from "./audio";
import { GlassButton, cx } from "./components/glass";
import { closeTop } from "./lib/escape";
import { api, useEvent, type Job, type ViewId } from "./lib/ipc";
import { applyLook, navOf, type Nav } from "./lib/look";
import { attempt, beforeClose, useApp, usePick } from "./lib/store";
import { checkOnStart } from "./lib/updates";
import { available, VIEWS } from "./shell/modules";
import { Dock, Rail, StatusBar, TopBar } from "./shell/Shell";
import { leaveFullscreen, toggleFullscreen } from "./shell/WindowButtons";

const loadIntro = () => import("./shell/Intro").then((m) => ({ default: m.Intro }));
const Intro = lazy(loadIntro);
const Tour = lazy(() => import("./shell/GuidedTour").then((m) => ({ default: m.Tour })));

const CrashReport = lazy(() => import("./shell/CrashReport").then((m) => ({ default: m.CrashReport })));

/** Says why the last run ended badly. Looking it up in Windows' log takes a moment, and nothing waits for it. */
async function lookForCrash() {
  const { incident, held, earlier } = await api.crashes.news();
  if (incident) useApp.setState({ crash: { incident, held } });
  if (earlier) useApp.getState().toast(`This PC or its graphics driver crashed ${earlier === 1 ? "once" : `${earlier} times`} in the last 30 days. Settings > Diagnostics tells you why.`);
  if (earlier) void api.crashes.told();
}

const pending = (jobs: Job[]) => jobs.filter((j) => j.state === "queued" || j.state === "running").length;

/** Backend events that matter whichever module is open. */
function useBackend() {
  const toast = useApp((s) => s.toast);
  useEffect(() => {
    void (async () => {
      try {
        const { view, ...boot } = await api.boot();
        const on = boot.settings.modules;
        // Coming back from the tray continues where the window was closed. A real start gets the intro and Home.
        const back = view && (view === "home" || available(on).includes(view)) ? view : "home";
        const intro = !view && boot.settings.appearance.intro ? 1 : 0;
        await Promise.all([VIEWS[back].load(), intro && loadIntro()]);
        useApp.setState({ ...boot, intro });
        useApp.getState().setView(back);
        const [capture, sample, jobs, warnings] = await Promise.all([api.capture.status(), api.lastSample(), api.editor.jobs(), api.startupWarnings()]);
        useApp.setState({ capture, sample, queue: pending(jobs) });
        warnings.forEach((w) => toast(w, "error"));
        // It should have come on with Holistic and did not. Without a click there was nobody to tell.
        if (boot.settings.capture.replayOnStart && !capture.replayArmed && capture.error) toast(`The replay buffer is off. ${capture.error}`, "error");
        // Once per real start, after everything else. Coming back from the tray is none.
        if (!view) setTimeout(() => void checkOnStart(), 5000);
        await lookForCrash().catch(() => {});
      } catch (e) {
        toast(`Could not reach the Holistic backend: ${String(e)}`, "error");
      }
    })();
  }, [toast]);
  useEvent("capture://status", (capture) => useApp.setState({ capture }));
  useEvent("capture://file", () => toast("Recording saved to your library"));
  useEvent("capture://clip", (c) => useApp.getState().clipSaved(c));
  useEvent("telemetry://sample", (sample) => useApp.setState({ sample }));
  useEvent("eco://policy", (policy) => useApp.setState({ policy }));
  useEvent("app://settings", (settings) => useApp.setState({ settings }));
  useEvent("snapback://trim", (t) => useApp.getState().trimUpdate(t));
  useEvent("app://error", (text) => toast(text, "error"));
  useEvent("app://closing", () => void Promise.allSettled([...beforeClose].map((save) => save())).then(api.windowSaved));
  useEvent("export://update", (job) => {
    if (job.state === "done" && job.kind === "export") useApp.getState().exportDone(job);
    if (job.state === "failed") toast(`${job.label}: ${job.error}`, "error");
    if (job.progress === 0 || job.progress === 1 || job.state !== "running")
      void attempt(api.editor.jobs()).then((jobs) => jobs && useApp.setState({ queue: pending(jobs) }));
  });
}

/** Keeps the root attributes in step; the stylesheet does the rest. Returns whether motion is reduced. */
function useAppearance(): boolean {
  const policy = useApp((s) => s.policy);
  const look = useApp((s) => s.settings?.appearance);
  const [reduced, setReduced] = useState(() => matchMedia("(prefers-reduced-motion: reduce)").matches);
  useEffect(() => {
    const q = matchMedia("(prefers-reduced-motion: reduce)");
    const motion = () => setReduced(q.matches);
    const focus = () => void (document.documentElement.dataset.focus = String(document.hasFocus()));
    focus();
    q.addEventListener("change", motion);
    window.addEventListener("focus", focus);
    window.addEventListener("blur", focus);
    return () => {
      q.removeEventListener("change", motion);
      window.removeEventListener("focus", focus);
      window.removeEventListener("blur", focus);
    };
  }, []);
  useEffect(() => {
    if (policy && look) applyLook(look, policy, reduced);
  }, [policy, look, reduced]);
  return reduced || !policy?.animations;
}

/** Clicks and keys would end up in a recording through the desktop sound, so they pause while one runs. */
function useSounds() {
  const sound = useApp((s) => s.settings?.sound);
  const recording = useApp((s) => s.capture?.state === "recording");
  const on = !!sound?.enabled && (sound.clicks || sound.typing) && !recording;
  useEffect(() => void syncSound(on ? sound : null), [on, sound]);
}

/** Esc closes one layer at a time and then leaves full screen. Ctrl+0 is Home, Ctrl+1 to 6 the modules in order. */
function useKeys() {
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      const { settings, setView, tour } = useApp.getState();
      if (!settings) return;
      const dialog = document.querySelector("dialog[open]");
      if (e.key === "Escape") {
        // A text box that used the key itself, a dialog, or a video in full screen: one press does one thing.
        if (e.defaultPrevented || e.repeat || e.isComposing || dialog || document.fullscreenElement) return;
        if (!closeTop()) void leaveFullscreen();
      } else if (e.key === "F11") void toggleFullscreen();
      else if (!e.ctrlKey || e.altKey || e.shiftKey || dialog || tour) return;
      else if (e.key.toLowerCase() === "f") document.getElementById("search")?.focus();
      else if (/^[0-9]$/.test(e.key)) {
        const id = (["home", ...available(settings.modules)] as ViewId[])[Number(e.key)];
        if (id) setView(id);
      } else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, []);
}

/** A crash in one module leaves the rest of the app usable. */
class ModuleBoundary extends Component<{ children: ReactNode }, { error?: string }> {
  state: { error?: string } = {};
  static getDerivedStateFromError = (e: unknown) => ({ error: String(e) });
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="glass m-auto max-w-md p-6 text-center">
        <p className="mb-1 font-semibold">This module hit an error</p>
        <p className="label mb-4 select-text">{this.state.error}</p>
        <GlassButton onClick={() => this.setState({ error: undefined })}>Reload module</GlassButton>
      </div>
    );
  }
}

function Toasts() {
  const { toasts, dismiss } = usePick("toasts", "dismiss");
  return (
    <div role="status" className="messages fixed z-50 flex w-[340px] flex-col gap-2">
      {toasts.map((t) => (
        <div key={t.id} className="glass-float over-page enter flex items-start gap-2 px-4 py-3">
          <span className={cx("flex-1 break-words select-text", t.kind === "error" && "text-bad")}>{t.text}</span>
          <button type="button" aria-label="Dismiss" className="mt-0.5 text-faint hover:text-ink" onClick={() => dismiss(t.id)}><X size={14} /></button>
        </div>
      ))}
    </div>
  );
}

/** The same message that appears over a game, for when Holistic itself is in front. */
function Clipped() {
  const c = useApp((s) => s.clipped);
  if (!c) return null;
  return (
    <div role="status" key={c.id} className="saved pointer-events-none fixed inset-x-0 z-50 flex justify-center">
      <div className="glass-float over-page clipped flex items-center gap-3 py-3 pr-6 pl-3.5">
        <span className="flex size-8 items-center justify-center rounded-[10px] bg-accent text-on-accent"><Check size={18} strokeWidth={2.6} aria-hidden /></span>
        <span><span className="block font-display text-[15px] leading-tight font-semibold">Clipped {Math.round(c.seconds)}s</span><span className="label">{c.game || "Saved to your library"}</span></span>
      </div>
    </div>
  );
}

/** From where the page settles in after the navigation moved, in pixels. */
const SETTLE: Record<Nav, string> = { left: "14px, 0", right: "-14px, 0", top: "0, 12px", "dock-top": "0, 12px", bottom: "0, -12px", "dock-bottom": "0, -12px", none: "0, 0" };

function Page({ nav }: { nav: Nav }) {
  const view = useApp((s) => s.view);
  const { View } = VIEWS[view];
  const main = useRef<HTMLElement>(null);
  const before = useRef(nav);
  // The window is laid out once, in its new shape. What moves after that is only transform and opacity.
  useLayoutEffect(() => {
    if (before.current === nav) return;
    before.current = nav;
    if (document.documentElement.dataset.motion !== "full") return;
    main.current!.animate([{ opacity: 0.3, transform: `translate(${SETTLE[nav]})` }, { opacity: 1, transform: "none" }], { duration: 280, easing: "cubic-bezier(0.2, 0, 0, 1)" });
  }, [nav]);
  return (
    <>
      <TopBar />
      {nav === "dock-top" ? <Dock key={nav} /> : nav === "dock-bottom" || nav === "none" ? null : <Rail key={nav} at={nav} />}
      <main ref={main} className={cx("flex flex-col pb-1", nav !== "left" && "pl-3", nav !== "right" && "pr-3")}>
        <ModuleBoundary key={view}>
          <Suspense fallback={null}>
            <div className="enter min-h-0 flex-1 overflow-auto pb-1"><View /></div>
          </Suspense>
        </ModuleBoundary>
      </main>
      <StatusBar />
    </>
  );
}

export default function App() {
  useBackend();
  const still = useAppearance();
  useSounds();
  useKeys();
  const nav = useApp((s) => s.settings && navOf(s.settings.appearance));
  const ready = !!nav;
  const { intro, tour, crash } = usePick("intro", "tour", "crash");
  // The opening animation has no background of its own: it stands on the same surface as the page, and the two trade
  // places by fading. `left` and `played` say which run has begun to fade out, and which is gone.
  const [left, setLeft] = useState(0);
  const [played, setPlayed] = useState(0);
  const [mounted, setMounted] = useState(false);
  const covered = intro > left;
  useEffect(() => {
    if (ready && !covered) setMounted(true);
  }, [ready, covered]);
  return (
    <div className="app h-full" data-nav={nav ?? undefined}>
      {ready && mounted && <div className="stage frame" data-on={!covered} inert={covered}><Page nav={nav} /></div>}
      {intro > played && <Suspense fallback={null}><Intro key={intro} still={still} again={mounted} onDrawn={() => setMounted(true)} onLeave={() => setLeft(intro)} onDone={() => setPlayed(intro)} /></Suspense>}
      {!covered && <Toasts />}
      <Clipped />
      {tour && !covered && <Suspense fallback={null}><Tour /></Suspense>}
      {crash && !covered && <Suspense fallback={null}><CrashReport key={crash.incident.at} {...crash} /></Suspense>}
    </div>
  );
}
