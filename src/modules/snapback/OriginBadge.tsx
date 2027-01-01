import { Globe, Monitor } from "lucide-react";
import type { CSSProperties } from "react";
import { cx } from "../../components/glass";
import type { Clip } from "../../lib/ipc";
import { hue, monogram } from "./origin";

type Source = Pick<Clip, "sourceKind" | "gameName">;
export const originStyle = (c: Source) => (c.sourceKind === "game" ? ({ "--hue": hue(c.gameName || "Game") } as CSSProperties) : undefined);

/** A game wears its own colour and letters. Desktop and browser recordings stay grey. Unknown ones say nothing. */
export function OriginBadge({ clip, solid }: { clip: Source; /** On top of a picture. */ solid?: boolean }) {
  const pill = cx("inline-flex h-[22px] max-w-full items-center gap-1.5 rounded-[7px] text-[11px]", solid && "on-picture bg-black/72 text-white");
  if (clip.sourceKind === "game") {
    const name = clip.gameName || "Game";
    return (
      <span className={cx("origin pr-2 font-semibold", pill)} style={originStyle(clip)} title={name}>
        <span aria-hidden className="origin-mono flex size-[22px] shrink-0 items-center justify-center rounded-[7px] font-display text-[10px] font-bold">{monogram(name)}</span>
        <span className="truncate">{name}</span>
      </span>
    );
  }
  if (clip.sourceKind === "unknown") return !solid && clip.gameName ? <span className={pill}>{clip.gameName}</span> : null;
  const [Icon, text] = clip.sourceKind === "browser" ? [Globe, "Browser"] : [Monitor, "Desktop"];
  return <span className={cx("px-2", pill, !solid && "text-dim")}><Icon size={12} aria-hidden />{text}</span>;
}
