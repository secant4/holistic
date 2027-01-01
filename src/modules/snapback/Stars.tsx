import { Star } from "lucide-react";
import { cx } from "../../components/glass";

/** Clicking the current rating clears it. */
export function Stars({ value, onChange }: { value: number; onChange: (v: number) => void }) {
  return (
    <span className="inline-flex">
      {[1, 2, 3, 4, 5].map((n) => (
        <button key={n} type="button" aria-label={`${n} ${n === 1 ? "star" : "stars"}`} aria-pressed={n <= value} onClick={() => onChange(n === value ? 0 : n)} className={cx("p-0.5", n <= value ? "text-warn" : "text-faint hover:text-ink")}>
          <Star size={15} fill={n <= value ? "currentColor" : "none"} />
        </button>
      ))}
    </span>
  );
}
