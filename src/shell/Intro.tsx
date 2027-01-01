import { useEffect, useRef, useState } from "react";

/** The name written by hand, as pen strokes in writing order with their share of the time in ms. */
const STROKES: [path: string, ms: number, width?: number][] = [
  ["M34 92C40 62 66 44 80 54C92 64 82 104 76 138C71 166 66 190 54 202C46 210 34 206 36 194", 270],
  ["M164 52C152 84 144 128 140 162C137 186 134 205 125 206C113 207 112 186 104 164C98 146 84 130 66 134C50 138 54 153 72 153C106 153 146 145 187 147", 420],
  ["M214 141C195 135 180 152 180 174C180 194 192 206 207 205C225 203 237 184 234 163C232 149 224 142 214 141C222 152 236 156 250 147C273 132 292 92 290 66C289 50 275 50 269 68C260 98 256 146 260 178C262 196 272 207 284 203C298 198 308 176 314 142C309 166 306 186 312 198C318 208 332 204 342 190C352 176 360 158 364 138C366 152 380 164 382 182C383 200 364 210 348 200C364 210 388 204 400 186C412 166 424 120 430 74C423 116 414 158 416 182C418 200 430 207 442 200C456 192 464 168 469 142C464 166 461 186 467 198C474 209 490 202 500 184C510 164 526 139 546 139C560 139 567 150 561 161", 980],
  ["M546 139C527 139 512 156 510 177C509 195 521 207 537 205C553 203 567 192 577 178", 190],
  ["M392 110L452 104", 90],
  ["M318 110l.1 0", 50, 11],
  ["M474 110l.1 0", 50, 11],
];
const HOLD = 380;
/** As long as the fades in index.css. */
const LEAVE = 420;
/** The page that is already open needs a moment to fade away first. */
const AGAIN = 200;

/**
 * Plays once, on the app's own surface. `onDrawn` is the time to prepare the page, `onLeave` the time to fade it in, and
 * `onDone` the end. Any click or key skips it. With reduced motion, and in Eco Mode, the name just fades in and out.
 */
export function Intro({ still, again, onDrawn, onLeave, onDone }: { still: boolean; again: boolean; onDrawn: () => void; onLeave: () => void; onDone: () => void }) {
  const [leaving, setLeaving] = useState(false);
  const [start] = useState(again && !still ? AGAIN : 0);
  const calls = useRef({ onDrawn, onLeave, onDone });
  calls.current = { onDrawn, onLeave, onDone };
  useEffect(() => {
    const drawn = still ? 260 : start + STROKES.reduce((n, [, ms]) => n + ms, 0);
    const timers = [setTimeout(() => calls.current.onDrawn(), drawn), setTimeout(() => setLeaving(true), drawn + (still ? 260 : HOLD))];
    // First in line, so the key that skips does nothing else: Esc would also leave full screen.
    const skip = (e: Event) => {
      e.preventDefault();
      e.stopPropagation();
      setLeaving(true);
    };
    const inputs = ["pointerdown", "keydown"] as const;
    inputs.forEach((i) => window.addEventListener(i, skip, true));
    return () => {
      timers.forEach(clearTimeout);
      inputs.forEach((i) => window.removeEventListener(i, skip, true));
    };
  }, [still, start]);
  useEffect(() => {
    if (!leaving) return;
    calls.current.onDrawn();
    // One frame for the page to be there, then both fade together.
    const frame = requestAnimationFrame(() => calls.current.onLeave());
    const timer = setTimeout(() => { calls.current.onLeave(); calls.current.onDone(); }, still ? 160 : LEAVE);
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  }, [leaving, still]);

  let at = start;
  return (
    <div role="img" aria-label="Holistic" className="intro" data-leaving={leaving} data-still={still}>
      <svg viewBox="0 0 640 260" fill="none" stroke="currentColor" strokeWidth="7.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
        <g transform="translate(36 0) skewX(-9)">
          {STROKES.map(([d, ms, width], i) => {
            const style = { animationDuration: `${ms}ms`, animationDelay: `${at}ms` };
            at += ms;
            return <path key={i} d={d} pathLength={1} strokeWidth={width} style={still ? undefined : style} />;
          })}
        </g>
      </svg>
    </div>
  );
}
