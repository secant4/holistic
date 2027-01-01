export interface Binding { input: string; action: "key" | "macro" | "disabled"; value: string }
export interface Profile {
  id: string; name: string; executables: string[]; dpiStages: number[]; activeDpi: number; pollingHz: number;
  bindings: Binding[]; lightingColor: string; notes: string;
}

export const POLLING_RATES = [125, 250, 500, 1000, 2000, 4000, 8000];
const FORMAT = "holistic.desk-profile";
/** Files exported before DeskCtrl got its name. */
const OLD_FORMAT = "holistic.deck-profile";
const VERSION = 1;

export const newProfile = (name = "New profile"): Profile => ({
  id: crypto.randomUUID(), name, executables: [], dpiStages: [800, 1600], activeDpi: 0, pollingHz: 1000,
  bindings: [], lightingColor: "#6fb7ff", notes: "",
});

export const duplicateProfile = (p: Profile): Profile => ({
  // App bindings stay with the original, otherwise two profiles would fight over one game.
  ...structuredClone(p), id: crypto.randomUUID(), name: `${p.name} copy`, executables: [],
});

export function exportProfile({ id: _, ...profile }: Profile): string {
  return JSON.stringify({ format: FORMAT, version: VERSION, profile }, null, 2);
}

/** Parse an exported file. Throws a readable message; always returns a new id. */
export function importProfile(text: string): Profile {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new Error("This file is not valid JSON");
  }
  const obj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
  if (!obj(raw) || (raw.format !== FORMAT && raw.format !== OLD_FORMAT) || !obj(raw.profile)) throw new Error("This is not a DeskCtrl profile");
  if (raw.version !== VERSION) throw new Error(`Unsupported profile version ${String(raw.version)}`);
  const p = raw.profile;
  const need = (ok: boolean, field: string) => {
    if (!ok) throw new Error(`Invalid profile: ${field}`);
  };
  const str = (v: unknown, max: number): v is string => typeof v === "string" && v.length <= max;
  const list = <T,>(v: unknown, max: number, item: (x: unknown) => x is T): v is T[] =>
    Array.isArray(v) && v.length <= max && v.every(item);

  const { name, executables, dpiStages, activeDpi, pollingHz, bindings, lightingColor, notes } = p;
  const isExe = (v: unknown): v is string => str(v, 260) && /^[^\\/:*?"<>|]+\.exe$/i.test(v);
  const isDpi = (v: unknown): v is number => Number.isInteger(v) && (v as number) >= 50 && (v as number) <= 50_000;
  const isBinding = (v: unknown): v is Binding =>
    obj(v) && str(v.input, 100) && v.input !== "" && str(v.value, 2000) && ["key", "macro", "disabled"].includes(v.action as string);

  if (!str(name, 100) || !name.trim()) throw new Error("Invalid profile: name");
  need(list(executables, 50, isExe), "executables");
  need(list(dpiStages, 10, isDpi) && dpiStages.length > 0, "dpiStages");
  need(Number.isInteger(activeDpi) && (activeDpi as number) >= 0 && (activeDpi as number) < (dpiStages as number[]).length, "activeDpi");
  need(POLLING_RATES.includes(pollingHz as number), "pollingHz");
  need(list(bindings, 200, isBinding), "bindings");
  need(str(lightingColor, 7) && /^#[0-9a-f]{6}$/i.test(lightingColor), "lightingColor");
  need(str(notes, 5000), "notes");
  return {
    id: crypto.randomUUID(), name: name.trim(), executables: executables as string[], dpiStages: dpiStages as number[],
    activeDpi: activeDpi as number, pollingHz: pollingHz as number,
    bindings: (bindings as Binding[]).map(({ input, action, value }) => ({ input, action, value })),
    lightingColor: lightingColor as string, notes: notes as string,
  };
}
