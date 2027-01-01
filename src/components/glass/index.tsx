import { X, type LucideIcon } from "lucide-react";
import { createContext, useContext, useEffect, useId, useRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import { split } from "../../lib/search";

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");

/** The words being searched for. Labels below it mark them. */
export const Highlight = createContext("");
export function Marked({ children }: { children: string }) {
  const query = useContext(Highlight);
  return query ? split(children, query).map((p, i) => (p.hit ? <mark key={i}>{p.text}</mark> : p.text)) : children;
}

export function GlassPanel({ title, actions, className, children }: { title?: string; actions?: ReactNode; className?: string; children: ReactNode }) {
  return (
    <section className={cx("glass p-4", className)}>
      {(title || actions) && (
        <header className="mb-3 flex min-h-[30px] items-center justify-between gap-3">
          <h2 className="text-[14px] font-semibold">{title && <Marked>{title}</Marked>}</h2>
          <div className="flex items-center gap-2">{actions}</div>
        </header>
      )}
      {children}
    </section>
  );
}

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "default" | "primary" | "danger" | "ghost";
  icon?: LucideIcon;
};
export function GlassButton({ variant = "default", icon: Icon, className, children, ...rest }: ButtonProps) {
  return (
    <button type="button" className={cx("control", variant !== "default" && `control-${variant}`, className)} {...rest}>
      {Icon && <Icon size={15} aria-hidden />}
      {children}
    </button>
  );
}

/** Icon-only button; the label is both the tooltip and the accessible name. */
export function IconButton({ label, active, className, ...rest }: Omit<ButtonProps, "children"> & { label: string; active?: boolean }) {
  return (
    <GlassButton
      variant="ghost" title={label} aria-label={label} aria-pressed={active}
      className={cx("w-8 !px-0", active && "chosen text-accent", className)} {...rest}
    />
  );
}

export function GlassToggle({ checked, onChange, label, hint, disabled }: {
  checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean;
}) {
  const id = useId();
  return (
    <div className="flex items-center justify-between gap-4 py-1.5">
      <label htmlFor={id}>
        <Marked>{label}</Marked>
        {hint && <div className="label"><Marked>{hint}</Marked></div>}
      </label>
      <button id={id} type="button" role="switch" aria-checked={checked} disabled={disabled} onClick={() => onChange(!checked)} className="shrink-0 rounded-full disabled:opacity-45">
        <Knob on={checked} />
      </button>
    </div>
  );
}

/** The moving part of a switch, also used inside the Eco pill. */
export function Knob({ on, small, tone = "bg-accent" }: { on: boolean; small?: boolean; tone?: string }) {
  return (
    <span aria-hidden className={cx("relative block rounded-full border border-(--hairline) bg-(--well)", small ? "h-4 w-7" : "h-[22px] w-10")}>
      <span data-on={on} className={cx("fades absolute -inset-px rounded-full", tone)} />
      <span
        className={cx("moves absolute top-px left-px rounded-full shadow-sm", on ? "bg-on-accent" : "bg-dim", small ? "size-3" : "size-[18px]")}
        style={{ transform: on ? `translateX(${small ? 12 : 18}px)` : undefined }}
      />
    </span>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="label mb-1 block"><Marked>{label}</Marked></span>
      {children}
      {hint && <span className="label mt-1 block"><Marked>{hint}</Marked></span>}
    </label>
  );
}

export function Select<T extends string | number>({ value, options, onChange, ...rest }: {
  value: T; options: { value: T; label: string; disabled?: boolean }[]; onChange: (v: T) => void; disabled?: boolean; "aria-label"?: string;
}) {
  // A saved choice can disappear (unplugged device, closed window); keep it visible.
  const known = options.some((o) => o.value === value);
  return (
    <select
      className="field" value={String(value)} {...rest}
      onChange={(e) => {
        const hit = options.find((o) => String(o.value) === e.target.value);
        if (hit) onChange(hit.value);
      }}
    >
      {!known && <option value={String(value)}>{String(value)} (not available)</option>}
      {options.map((o) => <option key={o.value} value={String(o.value)} disabled={o.disabled}>{o.label}</option>)}
    </select>
  );
}

/** Text input that saves when you leave it or press Enter, not on every key. */
export function TextField({ value, onCommit, clear, ...rest }: {
  value: string; /** Empty the box after saving, for "add" inputs. */ clear?: boolean; onCommit: (v: string) => void; placeholder?: string; "aria-label"?: string; type?: string; min?: number; max?: number;
}) {
  return (
    <input
      key={value} className="field" defaultValue={value} spellCheck={false} {...rest}
      onBlur={(e) => {
        if (e.target.value === value) return;
        onCommit(e.target.value);
        if (clear) e.target.value = "";
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault(); // gives the edit up, and nothing else
          e.currentTarget.value = value;
        }
        if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
      }}
    />
  );
}

/** With `onCommit`, moving it draws nothing in React: `onPreview` runs along, and the value is handed over on release. */
export function Slider({ label, value, min, max, step = 1, disabled, format, onChange, onPreview, onCommit }: {
  label: string; value: number; min: number; max: number; step?: number; disabled?: boolean; format: (v: number) => string;
  onChange?: (v: number) => void; onPreview?: (v: number) => void; onCommit?: (v: number) => void;
}) {
  const text = useRef<HTMLSpanElement>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!onChange) input.current!.value = String(value);
    text.current!.textContent = format(value);
  }, [value]);
  const commit = (e: { currentTarget: HTMLInputElement }) => +e.currentTarget.value !== value && onCommit?.(+e.currentTarget.value);
  return (
    <label className={cx("block", disabled && "opacity-45")}>
      <span className="label mb-1 flex justify-between"><span><Marked>{label}</Marked></span><span ref={text} className="text-ink tabular-nums">{format(value)}</span></span>
      <input
        ref={input} type="range" disabled={disabled} min={min} max={max} step={step} className="w-full accent-(--color-accent)"
        {...(onChange ? { value } : { defaultValue: value })}
        onChange={(e) => {
          if (text.current) text.current.textContent = format(+e.target.value);
          onChange?.(+e.target.value);
          onPreview?.(+e.target.value);
        }}
        onPointerUp={commit} onKeyUp={commit} onBlur={commit}
      />
    </label>
  );
}

export function Segmented<T extends string | number>({ value, options, onChange, label }: {
  value: T; options: { value: T; label: string }[]; onChange: (v: T) => void; label: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex rounded-[10px] border border-(--hairline) bg-(--well) p-[3px]">
      {options.map((o) => (
        <button
          key={o.value} type="button" role="radio" aria-checked={o.value === value} onClick={() => onChange(o.value)}
          className={cx("press relative h-6 rounded-[7px] px-2.5 whitespace-nowrap", o.value === value ? "text-ink" : "text-dim hover:text-ink")}
        >
          <span data-on={o.value === value} className="fades chosen absolute inset-0 rounded-[7px]" />
          <span className="relative">{o.label}</span>
        </button>
      ))}
    </div>
  );
}

const TONES = { neutral: "text-dim", accent: "text-accent", good: "text-good", warn: "text-warn", bad: "text-bad" };
export function GlassBadge({ tone = "neutral", children }: { tone?: keyof typeof TONES; children: ReactNode }) {
  return (
    <span className={cx("inline-flex h-[20px] items-center gap-1 rounded-full border border-(--hairline) bg-(--glass-2) px-2 text-[11px] whitespace-nowrap", TONES[tone])}>
      {children}
    </span>
  );
}

export function GlassModal({ title, onClose, children, wide }: { title: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => ref.current?.showModal(), []);
  return (
    <dialog
      ref={ref} onClose={onClose} aria-label={title} onClick={(e) => e.target === ref.current && onClose()}
      className={cx("glass-float enter m-auto max-h-[88vh] p-0 text-ink backdrop:bg-black/50", wide ? "w-[880px]" : "w-[440px]")}
    >
      <div className="p-5">
        <header className="mb-4 flex items-center justify-between gap-3">
          <h2 className="truncate text-[15px] font-semibold">{title}</h2>
          <IconButton label="Close" icon={X} onClick={onClose} />
        </header>
        {children}
      </div>
    </dialog>
  );
}

/** Shown until a view's first load finishes, or when that load failed. */
export function LoadState({ error, retry }: { error?: string; retry: () => void }) {
  if (!error) return <p role="status" className="label flex h-full min-h-48 items-center justify-center">Loading</p>;
  return (
    <div role="alert" className="flex h-full min-h-48 flex-col items-center justify-center gap-3 text-center">
      <p className="max-w-md text-bad select-text">{error}</p>
      <GlassButton onClick={retry}>Try again</GlassButton>
    </div>
  );
}

export function Empty({ icon: Icon, title, children }: { icon: LucideIcon; title: string; children?: ReactNode }) {
  return (
    <div className="flex h-full min-h-48 flex-col items-center justify-center gap-2 text-center">
      <Icon size={28} className="text-faint" aria-hidden />
      <div className="text-[14px] font-semibold">{title}</div>
      <div className="label flex max-w-sm flex-col items-center gap-3">{children}</div>
    </div>
  );
}
