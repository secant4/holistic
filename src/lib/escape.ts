import { useEffect, useRef } from "react";

const layers: (() => void)[] = [];

/** Adds something Esc can close. Call the result when it is gone. */
export function addLayer(close: () => void) {
  layers.push(close);
  return () => {
    const at = layers.lastIndexOf(close);
    if (at >= 0) layers.splice(at, 1);
  };
}
/** Closes what was opened last. False when there was nothing. */
export function closeTop(): boolean {
  const close = layers.at(-1);
  close?.();
  return !!close;
}

/** Esc closes this while `open`. One press closes one thing, the newest first; only then does it leave full screen. */
export function useEscape(close: () => void, open = true) {
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => (open ? addLayer(() => latest.current()) : undefined), [open]);
}
