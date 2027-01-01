import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState, type MouseEvent } from "react";
import { cx } from "../components/glass";

export const toggleFullscreen = async () => {
  const win = getCurrentWindow();
  await win.setFullscreen(!(await win.isFullscreen()));
};
export const leaveFullscreen = async () => {
  const win = getCurrentWindow();
  if (await win.isFullscreen()) await win.setFullscreen(false);
};

type Size = "normal" | "maximized" | "fullscreen";
function useWindowSize(): Size {
  const [size, setSize] = useState<Size>("normal");
  useEffect(() => {
    const win = getCurrentWindow();
    let timer = 0;
    const read = async () => setSize((await win.isFullscreen()) ? "fullscreen" : (await win.isMaximized()) ? "maximized" : "normal");
    void read();
    // Dragging an edge sends many of these; only where it ends matters.
    const off = win.onResized(() => {
      clearTimeout(timer);
      timer = window.setTimeout(read, 80);
    });
    return () => {
      clearTimeout(timer);
      void off.then((f) => f());
    };
  }, []);
  return size;
}

const MIDDLE: Record<Size, { label: string; title: string; glyph: string }> = {
  normal: { label: "Maximize", title: "Maximize (F11 for full screen)", glyph: "M1.5.5h7a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1Z" },
  maximized: { label: "Restore", title: "Restore (F11 for full screen)", glyph: "M1.5 2.5h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1ZM2.5.5h5a2 2 0 0 1 2 2v5" },
  fullscreen: { label: "Exit full screen", title: "Exit full screen (Esc)", glyph: "M4 .5V4H.5M6 .5V4h3.5M4 9.5V6H.5M6 9.5V6h3.5" },
};

/** Minimize, maximize and close where Windows has them, drawn like its own. Shift with the middle one goes full screen. */
export function WindowButtons() {
  const size = useWindowSize();
  const middle = MIDDLE[size];
  const resize = (e: MouseEvent) => (e.shiftKey || size === "fullscreen" ? toggleFullscreen() : getCurrentWindow().toggleMaximize());
  const button = (label: string, title: string, glyph: string, act: (e: MouseEvent) => unknown, close = false) => (
    <button type="button" tabIndex={-1} aria-label={label} title={title} onClick={act} className={cx("caption flex h-full w-[46px] items-center justify-center", close && "caption-close")}>
      <svg viewBox="0 0 10 10" className="size-2.5 overflow-visible" fill="none" stroke="currentColor" strokeWidth="1" strokeLinecap="round" strokeLinejoin="round" aria-hidden><path d={glyph} /></svg>
    </button>
  );
  return (
    <div className="flex h-full shrink-0" role="group" aria-label="Window">
      {button("Minimize", "Minimize", "M.5 5h9", () => getCurrentWindow().minimize())}
      {button(middle.label, middle.title, middle.glyph, resize)}
      {button("Close", "Close", "M.5.5l9 9M9.5.5l-9 9", () => getCurrentWindow().close(), true)}
    </div>
  );
}
