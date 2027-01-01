import type { SoundProfile } from "../lib/ipc";

/**
 * The sounds are calculated, not recorded: a short burst of noise for the contact, then two low resonances for the body of
 * the key. Little above 2 kHz and no ringing is what makes a keyboard sound "creamy".
 */
interface Voice {
  /** Body: pitch in Hz, and how quickly it dies away (1/s). */
  body: number; bodyDecay: number;
  /** The rounder "marble" tone on top. */
  marble: number; marbleDecay: number; marbleLevel: number;
  noise: number; noiseDecay: number;
  /** Everything above this is rolled off. */
  cutoff: number; seconds: number; level: number;
}

const KEYS: Record<SoundProfile, Voice> = {
  pom: { body: 196, bodyDecay: 62, marble: 560, marbleDecay: 95, marbleLevel: 0.5, noise: 0.55, noiseDecay: 260, cutoff: 1900, seconds: 0.11, level: 0.9 },
  tactile: { body: 245, bodyDecay: 85, marble: 830, marbleDecay: 140, marbleLevel: 0.42, noise: 0.75, noiseDecay: 320, cutoff: 2700, seconds: 0.085, level: 0.72 },
  muted: { body: 150, bodyDecay: 95, marble: 380, marbleDecay: 150, marbleLevel: 0.28, noise: 0.3, noiseDecay: 300, cutoff: 1000, seconds: 0.075, level: 0.34 },
};
const CLICK: Voice = { body: 420, bodyDecay: 210, marble: 1250, marbleDecay: 320, marbleLevel: 0.4, noise: 0.6, noiseDecay: 620, cutoff: 3600, seconds: 0.04, level: 0.5 };

/** Small repeatable random numbers, so a variant always sounds the same. */
function random(seed: number) {
  let s = (seed + 1) * 0x9e3779b9;
  return () => {
    s = Math.imul(s ^ (s >>> 15), 0x85ebca6b);
    s ^= s >>> 13;
    return ((s >>> 0) / 0xffffffff) * 2 - 1;
  };
}

function render(v: Voice, variant: number, rate: number): Float32Array<ArrayBuffer> {
  const rnd = random(variant);
  // No two keys on a real keyboard sound quite alike.
  const pitch = 1 + rnd() * 0.07;
  const marble = 1 + rnd() * 0.09;
  const out = new Float32Array(Math.round(v.seconds * rate));
  const a = 1 - Math.exp((-2 * Math.PI * v.cutoff) / rate);
  let [low1, low2, peak] = [0, 0, 0];
  for (let i = 0; i < out.length; i++) {
    const t = i / rate;
    const attack = Math.min(1, t / 0.0012);
    const raw = attack * (
      Math.sin(2 * Math.PI * v.body * pitch * t) * Math.exp(-v.bodyDecay * t) +
      Math.sin(2 * Math.PI * v.marble * marble * t) * Math.exp(-v.marbleDecay * t) * v.marbleLevel +
      rnd() * Math.exp(-v.noiseDecay * t) * v.noise
    );
    low1 += a * (raw - low1);
    low2 += a * (low1 - low2);
    // The last fifth fades to nothing, so a sound never ends in a click.
    out[i] = low2 * Math.min(1, (out.length - 1 - i) / (out.length * 0.2));
    peak = Math.max(peak, Math.abs(out[i]!));
  }
  for (let i = 0; i < out.length; i++) out[i] = (out[i]! / peak) * v.level;
  return out;
}

export const keySound = (profile: SoundProfile, variant: number, rate: number) => render(KEYS[profile], variant, rate);
export const clickSound = (variant: number, rate: number) => render(CLICK, 100 + variant, rate);
