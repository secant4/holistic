import { Circle, RefreshCw, Scissors, Square } from "lucide-react";
import { useEffect, useState } from "react";
import { Field, GlassBadge, GlassButton, GlassModal, GlassPanel, GlassToggle, IconButton, Segmented, Select, Slider } from "../../components/glass";
import { api, type AudioEndpoint, type CaptureSource, type Diagnostics, type PreflightCheck } from "../../lib/ipc";
import { attempt, usePick } from "../../lib/store";
import { Elapsed } from "../../shell/Shell";
import { canRecord } from "./preflight";
import { PreflightList, PreflightSummary } from "./PreflightPanel";
import { replayFit } from "./replay";

const ENCODERS = [
  { value: "h264_amf", label: "AMD AMF H.264" },
  { value: "hevc_amf", label: "AMD AMF HEVC" },
  { value: "libx264", label: "x264 (CPU)" },
];

export default function CaptureView() {
  const { settings, update, capture } = usePick("settings", "update", "capture");
  const [sources, setSources] = useState<CaptureSource[]>([]);
  const [devices, setDevices] = useState<{ desktop: AudioEndpoint[]; mic: AudioEndpoint[] }>({ desktop: [], mic: [] });
  const [checks, setChecks] = useState<PreflightCheck[]>();
  const [checkError, setCheckError] = useState<string>();
  const [showChecks, setShowChecks] = useState(false);
  const [diag, setDiag] = useState<Diagnostics>();
  const [busy, setBusy] = useState(false);
  const c = settings!.capture;
  const set = (patch: Partial<typeof c>) => update((s) => void Object.assign(s.capture, patch));

  const loadSources = () => attempt(api.capture.sources()).then((s) => s && setSources(s));
  useEffect(() => {
    void loadSources();
    void attempt(api.capture.audioDevices()).then((a) => a && setDevices(a));
  }, []);

  const recheck = async (fresh: boolean) => {
    try {
      setChecks(await api.capture.preflight(fresh));
      setCheckError(undefined);
      setDiag(await api.diagnostics());
    } catch (e) {
      setCheckError(String(e));
    }
  };
  // Device, encoder and folder choices all change the result.
  useEffect(() => void recheck(false), [settings!.capture, settings!.paths]);
  const blocked = !!checks && !canRecord(checks);
  // Coming back from installing FFmpeg by hand should just work.
  useEffect(() => {
    if (!blocked) return;
    const on = () => void recheck(true);
    window.addEventListener("focus", on);
    return () => window.removeEventListener("focus", on);
  }, [blocked]);

  const act = async (work: Promise<unknown>) => {
    setBusy(true);
    await attempt(work);
    setBusy(false);
  };
  const recording = capture?.state === "recording";
  const active = recording || !!capture?.replayArmed;
  const ready = !!checks && !blocked;
  const works = (id: string) => diag?.ffmpeg?.encoders.find((e) => e.id === id)?.works;
  const audio = (list: AudioEndpoint[]) => [{ value: "", label: "Off" }, { value: "default", label: "Windows default" }, ...list.map((d) => ({ value: d.id, label: d.name }))];
  const fit = replayFit(c);
  const low = diag?.storage.filter((s) => s.freeGb !== null && s.freeGb < settings!.paths.minFreeGb) ?? [];

  return (
    <div className="grid gap-3 lg:grid-cols-[1.15fr_1fr]">
      <GlassPanel className="lg:col-span-2">
        <div className="flex flex-wrap items-center gap-4">
          {recording ? (
            <GlassButton icon={Square} variant="danger" disabled={busy} className="!h-11 !px-5" onClick={() => act(api.capture.stop())}>
              Stop recording {capture.startedMs && <Elapsed since={capture.startedMs} />}
            </GlassButton>
          ) : (
            <GlassButton icon={Circle} variant="primary" disabled={busy || !ready} className="!h-11 !px-5" onClick={() => act(api.capture.start())}>Start recording</GlassButton>
          )}
          <GlassButton icon={Scissors} disabled={busy || !capture?.replayArmed} className="!h-11 !px-5" onClick={() => act(api.capture.saveClip())}>
            Save last {fit.seconds} s
          </GlassButton>
          <div className="min-w-[230px] flex-1">
            <GlassToggle
              label="Replay buffer" hint={`Keeps the last ${fit.seconds} seconds in memory, ready to save`} disabled={busy || !ready}
              checked={!!capture?.replayArmed} onChange={(on) => act(api.capture.setReplay(on))}
            />
          </div>
          <PreflightSummary checks={checks} onOpen={() => setShowChecks(true)} />
          <div className="label text-right">
            <div>{settings!.hotkeys.record || "No hotkey"}: record</div>
            <div>{settings!.hotkeys.clip || "No hotkey"}: save clip</div>
          </div>
        </div>
        {capture?.error && <p className="mt-3 text-bad select-text">{capture.error}</p>}
        {low.map((s) => <p key={s.label} className="mt-3 text-warn">{s.label}: {s.freeGb!.toFixed(0)} GB free in {s.path}</p>)}
      </GlassPanel>

      {(blocked || checkError) && (
        <GlassPanel title="Before you can record" className="lg:col-span-2"><PreflightList checks={checks} error={checkError} recheck={() => recheck(true)} /></GlassPanel>
      )}
      {showChecks && (
        <GlassModal title="Pre-flight check" onClose={() => setShowChecks(false)}><PreflightList checks={checks} error={checkError} recheck={() => recheck(true)} /></GlassModal>
      )}

      <fieldset disabled={active} className="contents">
        <GlassPanel title="Video" actions={active ? <GlassBadge>Locked while capturing</GlassBadge> : <IconButton label="Refresh sources" icon={RefreshCw} onClick={loadSources} />}>
          <div className="grid gap-3.5">
            <Field label="Source" hint={c.source.startsWith("window:") ? "Window capture uses GDI. Games and browsers may record black or as a still image; use the display instead." : undefined}>
              <Select value={c.source} onChange={(source) => set({ source })} options={sources.map((s) => ({ value: s.id, label: s.label, disabled: !s.available }))} />
            </Field>
            <div className="flex flex-wrap gap-4">
              <div>
                <span className="label mb-1 block">Resolution</span>
                <Segmented label="Resolution" value={c.height} onChange={(height) => set({ height })} options={[{ value: 0, label: "Source" }, { value: 1440, label: "1440p" }, { value: 1080, label: "1080p" }, { value: 720, label: "720p" }]} />
              </div>
              <div>
                <span className="label mb-1 block">Frame rate</span>
                <Segmented label="Frame rate" value={c.fps} onChange={(fps) => set({ fps })} options={[30, 60, 120].map((v) => ({ value: v, label: String(v) }))} />
              </div>
            </div>
            <Field label="Encoder" hint={diag?.ffmpeg && works(c.encoder) === false ? "This encoder failed its test, so the best working one is used instead." : undefined}>
              <Select value={c.encoder} onChange={(encoder) => set({ encoder })} options={ENCODERS.map((e) => ({ ...e, label: e.label + (works(e.value) === false ? " (not working here)" : "") }))} />
            </Field>
            <div>
              <span className="label mb-1 block">Rate control</span>
              <Segmented label="Rate control" value={c.rateMode} onChange={(rateMode) => set({ rateMode })} options={[{ value: "cbr", label: "Bitrate" }, { value: "cqp", label: "Constant quality" }]} />
            </div>
            {c.rateMode === "cbr"
              ? <Slider label="Bitrate" value={c.bitrateKbps} min={4000} max={100_000} step={1000} format={(v) => `${v / 1000} Mbps`} onCommit={(v) => set({ bitrateKbps: v })} />
              : <Slider label="Quality level (lower is better)" value={c.cqp} min={14} max={36} format={(v) => `CQP ${v}`} onCommit={(v) => set({ cqp: v })} />}
          </div>
        </GlassPanel>

        <GlassPanel title="Audio and replay">
          <div className="grid gap-3.5">
            <Field label="Desktop audio (track 1)" hint="Everything you hear through this device, including voice chat">
              <Select value={c.desktopAudio} onChange={(v) => set({ desktopAudio: v })} options={audio(devices.desktop)} />
            </Field>
            <Field label="Microphone (own track)" hint={c.mic ? "Recorded whenever you record or the replay buffer is on" : undefined}>
              <Select value={c.mic} onChange={(v) => set({ mic: v })} options={audio(devices.mic)} />
            </Field>
            <div>
              <span className="label mb-1 block">Replay length</span>
              <Segmented label="Replay length" value={c.replaySeconds} onChange={(v) => set({ replaySeconds: v })} options={[15, 30, 60, 120, 300].map((v) => ({ value: v, label: v < 120 ? `${v} s` : `${v / 60} min` }))} />
            </div>
            <Slider label="Replay bitrate" value={c.replayKbps} min={4000} max={60_000} step={1000} format={(v) => `${v / 1000} Mbps`} onCommit={(v) => set({ replayKbps: v })} />
            <Slider label="Replay memory limit" value={c.replayMemoryMb} min={16} max={1024} step={8} format={(v) => `${v} MB`} onCommit={(v) => set({ replayMemoryMb: v })} />
            {fit.fits
              ? <p className="label">Needs about {fit.needMb} MB of memory. Nothing is written to disk until you save a clip.</p>
              : (
                <div className="flex items-center justify-between gap-3">
                  <p className="text-warn">{fit.needMb} MB would be needed for {c.replaySeconds} s. The limit holds about {fit.seconds} s.</p>
                  {fit.needMb <= 1024 && <GlassButton onClick={() => set({ replayMemoryMb: Math.min(1024, Math.ceil(fit.needMb / 8) * 8) })}>Allow {Math.ceil(fit.needMb / 8) * 8} MB</GlassButton>}
                </div>
              )}
            <GlassToggle label="Show the mouse pointer in replays" hint="AMD's own capture is the lightest but leaves the pointer out. Recordings always show it." checked={c.replayPointer} onChange={(v) => set({ replayPointer: v })} />
          </div>
        </GlassPanel>
      </fieldset>
    </div>
  );
}
