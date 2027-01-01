import { Pause, Play, SkipBack } from "lucide-react";
import { useEffect, useRef } from "react";
import { cx, IconButton } from "../../components/glass";
import { preciseClock } from "../../lib/format";
import { fileUrl } from "../../lib/ipc";
import { useApp } from "../../lib/store";
import { seek, useEditor, usePlay } from "./store";
import { durationMs, endMs, videoAt, type Timeline, type TimelineClip } from "./timeline";

function Clock({ total }: { total: number }) {
  const ms = usePlay((s) => s.ms);
  return <span className="text-dim tabular-nums">{preciseClock(ms)} / {preciseClock(total)}</span>;
}

/** The preview hears only the source's first audio stream, and only while an A-track clip plays it. */
function audioGain(t: Timeline, c: TimelineClip, ms: number): number {
  const a = t.clips.find((a) => {
    const track = t.tracks.find((k) => k.id === a.trackId);
    return track?.kind === "audio" && !track.muted && !a.muted && a.audioStream === 0 && a.sourceId === c.sourceId && a.timelineStartMs <= ms && ms < endMs(a);
  });
  return a ? Math.min(1, a.volume) : 0;
}

export function Preview() {
  const video = useRef<HTMLVideoElement>(null);
  const playing = usePlay((s) => s.playing);
  const total = useEditor((s) => durationMs(s.history.present));

  useEffect(() => {
    const v = video.current!;
    let frame = 0;
    let last = performance.now();
    let shown: string | undefined;

    /** Point the element at whatever belongs under the playhead. */
    const sync = (force: boolean) => {
      const t = useEditor.getState().history.present;
      const { ms, playing } = usePlay.getState();
      const clip = videoAt(t, ms);
      const source = clip && t.sources.find((s) => s.id === clip.sourceId);
      v.style.visibility = clip ? "visible" : "hidden";
      if (!clip || !source) {
        v.pause();
        shown = undefined;
        return undefined;
      }
      const url = fileUrl(source.proxyPath ?? source.path);
      const changed = v.src !== url;
      if (changed) v.src = url;
      const at = (clip.sourceInMs + ms - clip.timelineStartMs) / 1000;
      if (force || changed || shown !== clip.id) {
        // Consecutive pieces of one recording play straight through without a seek.
        if (changed || Math.abs(v.currentTime - at) > 0.04) v.currentTime = at;
      }
      shown = clip.id;
      const gain = audioGain(t, clip, ms);
      v.muted = gain === 0;
      v.volume = gain;
      if (playing && v.paused) void v.play().catch(() => {});
      if (!playing && !v.paused) v.pause();
      return clip;
    };

    const tick = (now: number) => {
      const t = useEditor.getState().history.present;
      const { ms } = usePlay.getState();
      const clip = videoAt(t, ms);
      let next = ms + now - last;
      if (clip && shown === clip.id) {
        // The video is the clock while one is showing; a loading or seeking video holds the playhead.
        next = v.seeking || v.readyState < 2 ? ms : Math.max(ms, clip.timelineStartMs + v.currentTime * 1000 - clip.sourceInMs);
        if (v.ended) next = endMs(clip);
      }
      last = now;
      const end = durationMs(t);
      if (next >= end) usePlay.setState({ ms: end, playing: false });
      else {
        usePlay.setState({ ms: next });
        frame = requestAnimationFrame(tick);
      }
    };

    sync(true);
    const offPlay = usePlay.subscribe((s, old) => {
      if (s.playing !== old.playing) {
        cancelAnimationFrame(frame);
        last = performance.now();
        sync(true);
        if (s.playing) frame = requestAnimationFrame(tick);
      } else if (s.ms !== old.ms) {
        sync(!s.playing || Math.abs(s.ms - old.ms) > 250);
      }
    });
    const offEdit = useEditor.subscribe((s, old) => void (s.history.present !== old.history.present && sync(true)));
    const onError = () => v.src && useApp.getState().toast("This file cannot be previewed. Create a proxy to see it; exporting still works.", "error");
    v.addEventListener("error", onError);
    return () => {
      offPlay();
      offEdit();
      cancelAnimationFrame(frame);
      v.removeEventListener("error", onError);
      usePlay.setState({ playing: false });
      v.pause();
      v.removeAttribute("src");
      v.load(); // releases the decoder and the file handle
    };
  }, []);

  return (
    <div className="glass flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex min-h-0 flex-1 items-center justify-center bg-black">
        <video ref={video} className="h-full w-full object-contain" preload="auto" />
      </div>
      <div className="flex h-10 shrink-0 items-center justify-center gap-2">
        <IconButton label="Go to start" icon={SkipBack} onClick={() => seek(0)} />
        <IconButton label={playing ? "Pause (Space)" : "Play (Space)"} icon={playing ? Pause : Play} disabled={!total} className={cx(playing && "text-accent")} onClick={togglePlay} />
        <Clock total={total} />
      </div>
    </div>
  );
}

export function togglePlay() {
  const { playing, ms } = usePlay.getState();
  const total = durationMs(useEditor.getState().history.present);
  if (!playing && total && ms >= total) seek(0);
  usePlay.setState({ playing: !playing && total > 0 });
}
