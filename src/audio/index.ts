import type { SoundEngine, SoundOptions } from "./soundEngine";

let engine: SoundEngine | undefined;
let wanted: SoundOptions | null = null;

/** Brings the engine in line with the settings. `null` unloads it, audio device included. */
export async function syncSound(options: SoundOptions | null) {
  wanted = options;
  if (!options) {
    engine?.dispose();
    engine = undefined;
  } else if (engine) {
    engine.configure(options);
  } else {
    const { SoundEngine } = await import("./soundEngine");
    // The settings may have changed while the file was loading.
    if (wanted && !engine) engine = new SoundEngine(wanted);
  }
}

export const previewSound = () => engine?.preview();
