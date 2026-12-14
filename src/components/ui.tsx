import { useEffect, useId, useRef, useState, type ButtonHTMLAttributes, type InputHTMLAttributes, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { AudioLines, BookOpenText, BookText, ChartColumn, Check, ChevronDown, Cloud, FileAudio, History, Info, KeyRound, Mic, Settings, Sparkles, X, type LucideIcon } from "lucide-react";
import { useStore, type Page } from "../store";
import { levelToUnit } from "../lib/formatting";
import { prettyShortcut } from "../lib/shortcut";

type Variant = "primary" | "secondary" | "ghost" | "danger";

export function Button({
  variant = "secondary",
  size = "md",
  icon,
  busy,
  disabled,
  children,
  className = "",
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: "sm" | "md" | "lg"; icon?: ReactNode; busy?: boolean }) {
  return (
    <button
      type="button"
      className={`btn btn-${variant} btn-${size} ${children ? "" : "btn-icon-only"} ${className}`}
      {...rest}
      // After the spread on purpose: a busy button is always disabled, even when the caller passes disabled={false}.
      disabled={busy || disabled}
      aria-busy={busy || undefined}
    >
      {busy ? <span className="spinner" aria-hidden /> : icon}
      {children && <span>{children}</span>}
    </button>
  );
}

export function Card({
  title,
  description,
  actions,
  children,
  className = "",
  id,
}: {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
  id?: string;
}) {
  return (
    <section className={`card ${className}`} id={id} aria-label={typeof title === "string" ? title : undefined}>
      {(title || actions) && (
        <header className="card-head">
          {title && <h2>{title}</h2>}
          {actions && <div className="card-actions">{actions}</div>}
        </header>
      )}
      {description && <p className="card-desc">{description}</p>}
      {children}
    </section>
  );
}

const PAGE_ICONS: Partial<Record<Page, LucideIcon>> = {
  voice: Mic, studio: AudioLines, files: FileAudio, library: BookText, enhance: Sparkles, statistics: ChartColumn,
  cloud: Cloud, providers: KeyRound, settings: Settings, guide: BookOpenText, updates: History, about: Info,
};

export function PageHeader({ title, subtitle, actions }: { title: string; subtitle?: string; actions?: ReactNode }) {
  const Icon = PAGE_ICONS[useStore((s) => s.page)];
  return (
    <header className="page-head">
      <div className="page-title">
        {Icon && (
          <span className="page-icon" aria-hidden>
            <Icon size={22} />
          </span>
        )}
        <div>
          <h1>{title}</h1>
          {subtitle && <p className="muted">{subtitle}</p>}
        </div>
      </div>
      {actions && <div className="page-actions">{actions}</div>}
    </header>
  );
}

export function Toggle({ checked, onChange, label, hint, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string; disabled?: boolean }) {
  const id = useId();
  return (
    <div className="row-setting">
      <div className="row-text">
        <label htmlFor={id}>{label}</label>
        {hint && <p className="hint">{hint}</p>}
      </div>
      <button
        id={id}
        type="button"
        role="switch"
        aria-checked={checked}
        className={`switch ${checked ? "on" : ""}`}
        onClick={() => onChange(!checked)}
        disabled={disabled}
      >
        <span className="knob" />
      </button>
    </div>
  );
}

export function Field({ label, hint, children, error }: { label: string; hint?: ReactNode; children: ReactNode; error?: string | null }) {
  return (
    <div className="field">
      <span className="field-label">{label}</span>
      {children}
      {error ? <p className="field-error" role="alert">{error}</p> : hint ? <p className="hint">{hint}</p> : null}
    </div>
  );
}

/** A dropdown in the colours of the app. The list is drawn here, not by Windows, so it follows the theme, the corner radius and
 * the font. Keyboard: arrow keys, Home and End, Enter, Escape, and typing the first letters of an entry. */
export function Select<T extends string>({
  value,
  onChange,
  options,
  ariaLabel,
  disabled,
}: {
  value: T;
  onChange: (v: T) => void;
  options: Array<{ value: T; label: string; disabled?: boolean }>;
  ariaLabel?: string;
  disabled?: boolean;
}) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const typed = useRef({ text: "", at: 0 });
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState(0);
  const [place, setPlace] = useState({ left: 0, top: 0, width: 0, max: 300, up: false });
  const chosen = options.findIndex((o) => o.value === value);
  const usable = (i: number) => i >= 0 && i < options.length && !options[i]!.disabled;

  const show = () => {
    const r = button.current?.getBoundingClientRect();
    if (!r || disabled) return;
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const up = below < 180 && above > below;
    setPlace({ left: r.left, top: up ? r.top : r.bottom, width: r.width, max: Math.max(120, Math.min(340, up ? above : below)), up });
    setAt(usable(chosen) ? chosen : Math.max(0, options.findIndex((o) => !o.disabled)));
    setOpen(true);
  };
  const close = (focus = true) => {
    setOpen(false);
    if (focus) button.current?.focus();
  };
  const pick = (i: number) => {
    if (!usable(i)) return;
    close();
    if (options[i]!.value !== value) onChange(options[i]!.value);
  };
  const move = (from: number, step: number) => {
    for (let i = from + step; i >= 0 && i < options.length; i += step) if (usable(i)) return i;
    return from;
  };

  useEffect(() => {
    if (!open) return;
    const away = (e: Event) => {
      const t = e.target as Node;
      if (!list.current?.contains(t) && !button.current?.contains(t)) setOpen(false);
    };
    const leave = (e: Event) => {
      if (!list.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away, true);
    window.addEventListener("scroll", leave, true);
    window.addEventListener("resize", leave);
    window.addEventListener("blur", leave);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      window.removeEventListener("scroll", leave, true);
      window.removeEventListener("resize", leave);
      window.removeEventListener("blur", leave);
    };
  }, [open]);

  useEffect(() => {
    if (open) list.current?.querySelector<HTMLElement>(`[data-i="${at}"]`)?.scrollIntoView({ block: "nearest" });
  }, [open, at]);

  const onKey = (e: ReactKeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;
    if (!open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
        e.preventDefault();
        show();
      }
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === "Tab") {
      setOpen(false);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setAt((i) => move(i, 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setAt((i) => move(i, -1));
    } else if (e.key === "Home") {
      e.preventDefault();
      setAt(move(-1, 1));
    } else if (e.key === "End") {
      e.preventDefault();
      setAt(move(options.length, -1));
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      pick(at);
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const now = Date.now();
      const t = typed.current;
      t.text = now - t.at < 700 ? t.text + e.key.toLowerCase() : e.key.toLowerCase();
      t.at = now;
      const hit = options.findIndex((o, i) => usable(i) && o.label.toLowerCase().startsWith(t.text));
      if (hit >= 0) setAt(hit);
    }
  };

  return (
    <>
      <button
        ref={button}
        type="button"
        className={`select${open ? " open" : ""}`}
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={`${id}-list`}
        aria-label={ariaLabel}
        disabled={disabled}
        onClick={() => (open ? close(false) : show())}
        onKeyDown={onKey}
      >
        <span className="select-value">{options[chosen]?.label ?? ""}</span>
        <ChevronDown size={16} aria-hidden className="select-chevron" />
      </button>
      {open &&
        createPortal(
          <ul
            ref={list}
            id={`${id}-list`}
            role="listbox"
            aria-label={ariaLabel}
            className={`select-list${place.up ? " up" : ""}`}
            style={{ left: place.left, width: place.width, maxHeight: place.max, ...(place.up ? { bottom: window.innerHeight - place.top + 5 } : { top: place.top + 5 }) }}
          >
            {options.map((o, i) => (
              <li
                key={o.value}
                data-i={i}
                role="option"
                aria-selected={i === chosen}
                aria-disabled={o.disabled || undefined}
                className={`select-option${i === at ? " active" : ""}${i === chosen ? " chosen" : ""}`}
                onPointerEnter={() => usable(i) && setAt(i)}
                onClick={() => pick(i)}
              >
                <span>{o.label}</span>
                {i === chosen && <Check size={15} aria-hidden />}
              </li>
            ))}
          </ul>,
          document.body,
        )}
    </>
  );
}

/** A slider in the colours of the app: the part up to the handle is filled with the accent colour. Not the Windows slider. */
export function Range({ className = "", style, ...rest }: Omit<InputHTMLAttributes<HTMLInputElement>, "type">) {
  const min = Number(rest.min ?? 0);
  const max = Number(rest.max ?? 100);
  const value = Number(rest.value ?? min);
  const fill = max > min ? Math.max(0, Math.min(100, ((value - min) / (max - min)) * 100)) : 0;
  return <input {...rest} type="range" className={`range ${className}`.trim()} style={{ ...style, ["--fill" as string]: `${fill}%` }} />;
}

export function Segmented<T extends string>({ value, onChange, options, ariaLabel }: { value: T; onChange: (v: T) => void; options: Array<{ value: T; label: string }>; ariaLabel: string }) {
  return (
    <div
      className="segmented"
      role="radiogroup"
      aria-label={ariaLabel}
      onKeyDown={(e) => {
        // Radio-group keyboard pattern: arrows move the selection; only the selected option is a Tab stop.
        const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
        if (!step) return;
        e.preventDefault();
        const i = Math.max(0, options.findIndex((o) => o.value === value));
        const next = (i + step + options.length) % options.length;
        onChange(options[next].value);
        (e.currentTarget.children[next] as HTMLElement | undefined)?.focus();
      }}
    >
      {options.map((o, idx) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          tabIndex={value === o.value || (idx === 0 && !options.some((x) => x.value === value)) ? 0 : -1}
          className={value === o.value ? "active" : ""}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function LevelMeter({ rms, peak, active }: { rms: number; peak: number; active: boolean }) {
  const level = active ? levelToUnit(rms) : 0;
  const pk = active ? levelToUnit(peak) : 0;
  return (
    <div className="meter" role="meter" aria-label="Microphone level" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(level * 100)}>
      <div className="meter-fill" style={{ transform: `scaleX(${level})` }} />
      <div className="meter-peak" style={{ left: `${pk * 100}%`, opacity: pk > 0.02 ? 1 : 0 }} />
      {pk > 0.97 && <span className="meter-clip">Clipping</span>}
    </div>
  );
}

export function Kbd({ accel }: { accel: string }) {
  if (!accel) return <span className="muted">Not set</span>;
  return (
    <span className="kbd-group">
      {prettyShortcut(accel).map((k, i) => (
        <kbd key={i}>{k}</kbd>
      ))}
    </span>
  );
}

export function Empty({ icon, title, children }: { icon?: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      {icon && (
        <div className="empty-icon" aria-hidden="true">
          {icon}
        </div>
      )}
      <h3>{title}</h3>
      {children && <div className="muted">{children}</div>}
    </div>
  );
}

export function Badge({ tone = "neutral", children }: { tone?: "neutral" | "good" | "warn" | "bad" | "accent" | "outline"; children: ReactNode }) {
  return <span className={`badge badge-${tone}`}>{children}</span>;
}

const FOCUSABLE = 'input:not([disabled]), textarea:not([disabled]), select:not([disabled]), button:not([disabled]), [href], [tabindex]:not([tabindex="-1"])';

export function Modal({ title, onClose, children, footer }: { title: string; onClose: () => void; children: ReactNode; footer?: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useId();
  // Keep the latest onClose without re-running the mount effect (which would move focus on every parent render).
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    const first = ref.current?.querySelector<HTMLElement>("input, textarea, select") ?? ref.current?.querySelector<HTMLElement>(".modal-foot .btn-primary, .modal-foot button");
    first?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        closeRef.current();
        return;
      }
      // Focus trap: Tab cycles inside the dialog.
      if (e.key === "Tab" && ref.current) {
        const items = Array.from(ref.current.querySelectorAll<HTMLElement>(FOCUSABLE));
        if (!items.length) return;
        const a = items[0];
        const z = items[items.length - 1];
        if (e.shiftKey && document.activeElement === a) {
          e.preventDefault();
          z.focus();
        } else if (!e.shiftKey && document.activeElement === z) {
          e.preventDefault();
          a.focus();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      prev?.focus();
    };
  }, []);
  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal" role="dialog" aria-modal="true" aria-labelledby={titleId} ref={ref}>
        <header className="modal-head">
          <h2 id={titleId}>{title}</h2>
          <button type="button" className="icon-btn" aria-label="Close" onClick={onClose}>
            <X size={18} />
          </button>
        </header>
        <div className="modal-body">{children}</div>
        {footer && <footer className="modal-foot">{footer}</footer>}
      </div>
    </div>
  );
}

export function Progress({ value, label }: { value: number | null; label?: string }) {
  return (
    <div className={`progress ${value == null ? "indeterminate" : ""}`} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={value == null ? undefined : Math.round(value * 100)}>
      <div className="progress-fill" style={value == null ? undefined : { transform: `scaleX(${Math.max(0, Math.min(1, value))})` }} />
    </div>
  );
}
