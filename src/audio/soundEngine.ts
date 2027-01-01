import type { SoundProfile } from "../lib/ipc";
import { clickSound, keySound } from "./synth";

/*
 * Loaded only while sounds are on, and gone with the window. Every sound is rendered once into a small buffer. Playing one
 * starts a buffer source, which the audio thread does alone; the volume nodes are reused.
 */
const KEY_VARIANTS = 8;
const CLICK_VARIANTS = 3;
const VOICES = 10;
/** A running audio device costs processor time even in silence. */
const SLEEP_AFTER_MS = 8000;

export interface SoundOptions { volume: number; clicks: boolean; typing: boolean; profile: SoundProfile }

const CLICKABLE = "button, a[href], summary, select, label, [role=tab], input[type=radio], input[type=checkbox], input[type=color]";
const TYPEABLE = "textarea, input:not([type]), input[type=text], input[type=search], input[type=number]";
const SILENT = new Set(["Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock", "Escape", "Tab", "Dead", "Process"]);
const LARGE = new Set([" ", "Enter", "Backspace"]);

export class SoundEngine {
  private ctx?: AudioContext;
  private master?: GainNode;
  private voices: GainNode[] = [];
  private keys: AudioBuffer[] = [];
  private clicks: AudioBuffer[] = [];
  private profile?: SoundProfile;
  private next = 0;
  private lastKey = -1;
  private lastUse = 0;
  private sleeper?: ReturnType<typeof setTimeout>;
  private options: SoundOptions;

  constructor(options: SoundOptions) {
    this.options = options;
    document.addEventListener("pointerdown", this.onPointer, { capture: true, passive: true });
    document.addEventListener("keydown", this.onKey, { capture: true, passive: true });
  }

  configure(options: SoundOptions) {
    this.options = options;
    if (this.master) this.master.gain.value = this.gain();
    if (this.ctx) this.prepare();
  }

  /** Lets the settings page play a few keys as a sample. */
  preview() {
    for (let i = 0; i < 5; i++) setTimeout(() => this.key(i === 4), i * 115 + (i % 2) * 24);
  }

  dispose() {
    document.removeEventListener("pointerdown", this.onPointer, { capture: true });
    document.removeEventListener("keydown", this.onKey, { capture: true });
    clearTimeout(this.sleeper);
    void this.ctx?.close();
    this.ctx = undefined;
  }

  /** Half the slider should sound like half as loud. */
  private gain = () => (this.options.volume / 100) ** 2 * 1.4;

  private onPointer = (e: PointerEvent) => {
    if (!this.options.clicks || e.button !== 0 || !(e.target instanceof Element)) return;
    const hit = e.target.closest<HTMLElement>(CLICKABLE);
    if (hit && !hit.matches(":disabled")) this.click();
  };

  private onKey = (e: KeyboardEvent) => {
    if (!this.options.typing || SILENT.has(e.key) || e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.target instanceof Element && e.target.matches(TYPEABLE)) this.key(LARGE.has(e.key), e.repeat);
  };

  click() {
    this.start();
    this.play(this.clicks[this.next % CLICK_VARIANTS], 0.97 + Math.random() * 0.06, 0.9 + Math.random() * 0.1);
  }

  key(large: boolean, held = false) {
    this.start();
    // Never the same variant twice in a row, which is what gives a sample away.
    this.lastKey = (this.lastKey + 1 + Math.floor(Math.random() * (KEY_VARIANTS - 1))) % KEY_VARIANTS;
    const rate = (large ? 0.84 : 1) * (0.965 + Math.random() * 0.07);
    this.play(this.keys[this.lastKey], rate, (held ? 0.4 : 0.78) + Math.random() * 0.22);
  }

  /** Browsers allow sound only after the first click or key, so nothing is set up before that. */
  private start() {
    if (!this.ctx) {
      const ctx = new AudioContext({ latencyHint: "interactive" });
      const master = ctx.createGain();
      master.gain.value = this.gain();
      master.connect(ctx.destination);
      this.voices = Array.from({ length: VOICES }, () => {
        const g = ctx.createGain();
        g.connect(master);
        return g;
      });
      const rate = ctx.sampleRate;
      this.clicks = Array.from({ length: CLICK_VARIANTS }, (_, i) => this.buffer(ctx, clickSound(i, rate)));
      [this.ctx, this.master] = [ctx, master];
      this.prepare();
    }
    if (this.ctx.state === "suspended") void this.ctx.resume();
    this.lastUse = performance.now();
    this.sleeper ??= setTimeout(this.sleep, SLEEP_AFTER_MS);
  }

  private sleep = () => {
    const left = this.lastUse + SLEEP_AFTER_MS - performance.now();
    this.sleeper = left > 50 ? setTimeout(this.sleep, left) : undefined;
    if (!this.sleeper) void this.ctx?.suspend();
  };

  private prepare() {
    const { profile } = this.options;
    if (profile === this.profile || !this.ctx) return;
    const ctx = this.ctx;
    this.keys = Array.from({ length: KEY_VARIANTS }, (_, i) => this.buffer(ctx, keySound(profile, i, ctx.sampleRate)));
    this.profile = profile;
  }

  private buffer(ctx: AudioContext, data: Float32Array<ArrayBuffer>) {
    const b = ctx.createBuffer(1, data.length, ctx.sampleRate);
    b.copyToChannel(data, 0);
    return b;
  }

  private play(buffer: AudioBuffer | undefined, rate: number, level: number) {
    const voice = this.voices[this.next++ % VOICES];
    if (!this.ctx || !buffer || !voice) return;
    voice.gain.value = level;
    const source = this.ctx.createBufferSource();
    source.buffer = buffer;
    source.playbackRate.value = rate;
    source.connect(voice);
    source.start();
  }
}
