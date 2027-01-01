import type { Policy } from "./ipc";

/** Root attributes the stylesheet keys off. Motion is off in Eco Mode or when Windows asks for it. */
export function ecoAttributes(p: Pick<Policy, "eco" | "blur" | "animations">, reducedMotion: boolean) {
  return {
    eco: String(p.eco),
    glass: p.blur ? "blur" : "solid",
    motion: p.animations && !reducedMotion ? "full" : "reduced",
  };
}
