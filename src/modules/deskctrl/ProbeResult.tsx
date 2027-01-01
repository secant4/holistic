import { Copy, X } from "lucide-react";
import { GlassButton, GlassPanel, IconButton } from "../../components/glass";
import type { DeskPart } from "../../lib/ipc";
import { attempt, useApp } from "../../lib/store";
import { asText, finding, usage, verdict } from "./battery";

/** What a keyboard says about its parts, for finding out where its battery level is. */
export function ProbeResult({ parts, onClose }: { parts: DeskPart[]; onClose: () => void }) {
  const copy = () => attempt(navigator.clipboard.writeText(asText(parts)).then(() => useApp.getState().toast("Copied the list")));
  return (
    <GlassPanel title="What the keyboard says about itself" actions={<IconButton label="Close the list" icon={X} onClick={onClose} />}>
      <p className="label mb-3 max-w-[78ch]">{verdict(parts)}</p>
      {!!parts.length && (
        <>
          <div className="overflow-x-auto">
            <table className="w-full text-left text-[12px] tabular-nums select-text">
              <thead className="text-dim"><tr>{["Part", "Usage", "Input", "Output", "Feature", "Found"].map((h) => <th key={h} className="pr-5 pb-1.5 font-medium whitespace-nowrap">{h}</th>)}</tr></thead>
              <tbody>
                {parts.map((p) => (
                  <tr key={p.name} className="border-t border-(--hairline)">
                    <td className="py-1.5 pr-5 whitespace-nowrap">{p.name}</td>
                    <td className="pr-5">{usage(p)}</td>
                    {[p.sizes?.input, p.sizes?.output, p.sizes?.feature].map((n, i) => <td key={i} className="pr-5">{n ?? "–"}</td>)}
                    <td className="break-all text-dim">{finding(p)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-3"><GlassButton icon={Copy} onClick={copy}>Copy list</GlassButton><span className="label">Sizes in bytes. The list has no serial number.</span></div>
        </>
      )}
    </GlassPanel>
  );
}
