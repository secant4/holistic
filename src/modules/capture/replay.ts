import type { Settings } from "../../lib/ipc";

type ReplaySettings = Pick<Settings["capture"], "replaySeconds" | "replayKbps" | "replayMemoryMb" | "desktopAudio" | "mic">;

/** Keyframes come every 2 seconds, and the buffer only drops whole stretches between them. */
const GOP_SECONDS = 2;
const AUDIO_KBPS = 160;
/** What MPEG-TS and a busy encoder add to the nominal bitrate, as measured. */
const PACKAGING = 1.11;

/** Memory the chosen length needs, and how many seconds the memory limit really holds. */
export function replayFit(c: ReplaySettings) {
  const tracks = [c.desktopAudio, c.mic].filter(Boolean).length;
  const bytesPerSecond = ((c.replayKbps + tracks * AUDIO_KBPS) * 1000 * PACKAGING) / 8;
  const needMb = Math.ceil((bytesPerSecond * (c.replaySeconds + GOP_SECONDS)) / 1e6);
  const holds = Math.max(0, Math.floor((c.replayMemoryMb * 1e6) / bytesPerSecond) - GOP_SECONDS);
  return { needMb, seconds: Math.min(c.replaySeconds, holds), fits: needMb <= c.replayMemoryMb };
}
