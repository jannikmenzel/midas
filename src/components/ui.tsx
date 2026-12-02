import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { AlertCircle, Check, CheckCircle2, Eye, EyeOff, X } from "lucide-react";
import { errorMessage } from "../lib/api";
import { money } from "../lib/format";
import { t } from "../lib/i18n";
import { isRevealed, whenRevealed } from "../lib/splash";
import { COMPACT_QUERY, IS_MAC, isTouch, keys, useCompact } from "../lib/platform";
import { usePrivacy } from "../lib/privacy";

import { BottomSheet, useBackClose, useEscape, useFrozen, usePresence } from "./overlay";
import { Button, cx, IconButton } from "./ui-base";
import { useFloatingPanel } from "./ui-fields";

export { Button, CategoryDot, cx, IconButton, Input } from "./ui-base";
export { CurrencySelect, DateInput, IbanInput, PickSelect, Select, Textarea, useFloatingPanel, type PickOption } from "./ui-fields";
export { usePresence, type PresenceState } from "./overlay";

export function Field({ label, hint, children, className }: { label: string; hint?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <label className={cx("flex flex-col gap-1", className)}>
      <span className="text-xs font-medium text-muted">{label}</span>
      {children}
      {hint && <span className="text-xs text-muted">{hint}</span>}
    </label>
  );
}

export function Section({ title, children, framed }: { title: string; children: ReactNode; framed?: boolean }) {
  return (
    <section className={cx("flex flex-col gap-3", framed && "rounded-lg border border-line p-3")}>
      <h3 className="text-xs font-semibold tracking-wide text-muted uppercase">{title}</h3>
      {children}
    </section>
  );
}

export function Toggle({ checked, onChange, label, hint, desktopHint }: { checked: boolean; onChange: (v: boolean) => void; label: string; hint?: string; desktopHint?: boolean }) {
  return (
    <label className="flex cursor-pointer items-start justify-between gap-4">
      <span className="flex flex-col">
        <span className="text-body">{label}</span>
        {hint && <span className={cx("text-xs text-muted", desktopHint && "max-md:hidden")}>{hint}</span>}
      </span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={cx("relative mt-0.5 h-5 w-9 shrink-0 rounded-full shadow-[inset_0_1px_2px_rgb(0_0_0/0.18)] transition-colors touch:h-7 touch:w-12", checked ? "bg-accent" : "bg-line")}
      >
        <span
          className={cx(
            "absolute top-0.5 size-4 rounded-full shadow-[var(--raised-shadow)] transition-all touch:size-6",
            checked ? "raised left-[18px] bg-panel touch:left-[22px]" : "left-0.5 bg-thumb-off",
          )}
        />
      </button>
    </label>
  );
}

export function Checkbox({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label?: string }) {
  return (
    <span className="relative inline-flex size-3.5 shrink-0 touch:size-5">
      <input
        type="checkbox"
        aria-label={label}
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
        onClick={(e) => e.stopPropagation()}
        className="peer size-full cursor-pointer appearance-none rounded-[4px] border border-fg/30 bg-panel transition-colors checked:border-accent checked:bg-accent focus-visible:ring-3 focus-visible:ring-fg/10 touch:rounded-md"
      />
      <Check aria-hidden strokeWidth={3} className="pointer-events-none absolute inset-0 m-auto size-2.5 text-accent-fg opacity-0 transition-opacity peer-checked:opacity-100 touch:size-3.5" />
    </span>
  );
}

export function MultiSelect({
  options,
  value,
  onChange,
  label,
  icon,
}: {
  options: { value: string; label: string; count?: number }[];
  value: string[];
  onChange: (v: string[]) => void;
  label: string;
  icon: ReactNode;
}) {
  const popover = useFloatingPanel(Math.min(360, options.length * 36 + 80), 288, label);
  const toggle = (v: string) => onChange(value.includes(v) ? value.filter((x) => x !== v) : [...value, v]);

  return (
    <div ref={popover.anchor} className="relative">
      <button
        type="button"
        aria-haspopup="listbox"
        aria-expanded={popover.open}
        aria-label={label}
        title={value.length ? `${label} (${value.length})` : label}
        onClick={() => (popover.open ? popover.hide() : popover.show())}
        className={cx(
          "relative inline-flex size-8 items-center justify-center rounded-md hover:bg-hover hover:text-fg touch:size-11 touch:rounded-lg",
          value.length > 0 || popover.open ? "bg-hover text-fg" : "text-fg/70",
        )}
      >
        {icon}
        {value.length > 0 && <span aria-hidden className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-fg touch:top-2 touch:right-2" />}
      </button>
      {popover.panel(
        <>
          {!popover.compact && <div className="px-3 pt-2 pb-1 text-2xs font-medium tracking-wide text-muted uppercase">{label}</div>}
          <ul role="listbox" aria-label={label} aria-multiselectable className="min-h-0 flex-1 overflow-y-auto py-1 md:max-h-72">
            {options.length === 0 && <li className="px-3 py-2 text-body text-muted">{t("No results")}</li>}
            {options.map((o) => (
              <li key={o.value}>
                <label className="flex cursor-pointer items-center gap-2.5 px-3 py-1.5 text-body hover:bg-subtle touch:gap-3.5 touch:px-4 touch:py-3">
                  <Checkbox checked={value.includes(o.value)} onChange={() => toggle(o.value)} />
                  <span className="min-w-0 flex-1 truncate" title={o.label}>
                    {o.label}
                  </span>
                  {o.count !== undefined && <span className="tabular text-2xs text-muted">{o.count}</span>}
                </label>
              </li>
            ))}
          </ul>
          {value.length > 0 && (
            <div className="border-t border-line px-3 py-1.5 touch:px-4 touch:py-2">
              <button type="button" onClick={() => onChange([])} className="text-xs text-muted hover:text-fg touch:py-2">
                {t("Clear selection")}
              </button>
            </div>
          )}
        </>,
      )}
    </div>
  );
}

type Tone = "neutral" | "pos" | "neg" | "warn" | "info";

const TONES: Record<Tone, string> = {
  neutral: "bg-subtle text-muted",
  pos: "bg-pos/12 text-pos",
  neg: "bg-neg/12 text-neg",
  warn: "bg-warn/14 text-warn",
  info: "bg-info/12 text-info",
};

export function Badge({ tone = "neutral", children, className, style }: { tone?: Tone; children: ReactNode; className?: string; style?: CSSProperties }) {
  return <span className={cx("inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-2xs font-medium whitespace-nowrap", TONES[tone], className)} style={style}>{children}</span>;
}

export function CategoryBadge({ color, children, className }: { color: string | null | undefined; children: ReactNode; className?: string }) {
  return (
    <Badge className={cx("max-w-full", className)} style={color ? { background: `color-mix(in srgb, ${color} 12%, transparent)`, color: `color-mix(in srgb, ${color} 55%, var(--fg))` } : undefined}>
      <span className="truncate">{children}</span>
    </Badge>
  );
}

export function Amount({ cents, currency = "EUR", className, signed = true }: { cents: number; currency?: string; className?: string; signed?: boolean }) {
  return (
    <span className={cx("tabular whitespace-nowrap", signed && cents > 0 && "text-pos", className)}>{money(cents, currency, { sign: signed })}</span>
  );
}

export const prefersReducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export function AnimatedMoney({ cents, currency = "EUR", duration = 600, className }: { cents: number; currency?: string; duration?: number; className?: string }) {
  const [value, setValue] = useState(() => (prefersReducedMotion() ? cents : 0));
  const current = useRef(value);
  useEffect(() => {
    if (prefersReducedMotion()) {
      current.current = cents;
      setValue(cents);
      return;
    }
    const from = current.current;
    if (from === cents) return;
    let frame = 0;
    let live = true;
    const run = () => {
      const start = performance.now();
      frame = requestAnimationFrame(function tick(now) {
        const progress = Math.min(1, Math.max(0, (now - start) / duration));
        current.current = progress === 1 ? cents : from + (cents - from) * (1 - Math.pow(1 - progress, 4));
        setValue(current.current);
        if (progress < 1) frame = requestAnimationFrame(tick);
      });
    };
    if (isRevealed()) run();
    else whenRevealed().then(() => live && run());
    return () => {
      live = false;
      cancelAnimationFrame(frame);
    };
  }, [cents, duration]);
  return (
    <span className={cx("inline-grid justify-items-end", className)}>
      <span data-final aria-hidden="true" className="invisible col-start-1 row-start-1">{money(cents, currency)}</span>
      <span data-count aria-hidden="true" className="col-start-1 row-start-1">{money(Math.round(value), currency)}</span>
      <span className="sr-only">{money(cents, currency)}</span>
    </span>
  );
}

export function Card({ children, className, title, meta, actions }: { children: ReactNode; className?: string; title?: string; meta?: ReactNode; actions?: ReactNode }) {
  return (
    <section className={cx("surface rounded-[10px] border border-line bg-panel", className)}>
      {(title || actions) && (
        <header className="flex h-11 items-center justify-between gap-2 border-b border-line px-4">
          {title && (
            <div className="flex min-w-0 items-baseline gap-2">
              <h2 className="text-body font-medium">{title}</h2>
              {meta}
            </div>
          )}
          {actions}
        </header>
      )}
      {children}
    </section>
  );
}

export function Kpi({
  label,
  value,
  sub,
  tone,
  onClick,
  className,
}: {
  label: ReactNode;
  value: ReactNode;
  sub?: ReactNode;
  tone?: "pos" | "neg" | "warn";
  onClick?: () => void;
  className?: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={!onClick}
      className={cx(
        "surface flex min-w-0 flex-col gap-1 rounded-[10px] border border-line bg-panel p-4 text-left enabled:hover:bg-subtle enabled:hover:bg-none disabled:cursor-default touch:rounded-xl touch:enabled:active:bg-subtle touch:enabled:active:bg-none",
        className,
      )}
    >
      <span className="text-xs text-muted">{label}</span>
      <span className="mt-auto flex flex-col gap-1">
        <span className={cx("tabular text-xl font-semibold tracking-tight whitespace-nowrap max-md:text-lg", tone === "pos" && "text-pos", tone === "neg" && "text-neg", tone === "warn" && "text-warn")}>
          {value}
        </span>
        {sub && <span className="text-xs text-muted">{sub}</span>}
      </span>
    </button>
  );
}

export function PrivacyToggle({ className }: { className?: string }) {
  const [masked, setMasked] = usePrivacy();
  const label = masked ? t("Show amounts") : t("Hide amounts");
  return (
    <button
      type="button"
      onClick={() => setMasked(!masked)}
      aria-label={label}
      title={isTouch() ? label : `${label} (${keys("⇧⌘H", "Ctrl+Shift+H")})`}
      aria-pressed={masked}
      className={cx("inline-flex size-8 shrink-0 items-center justify-center rounded-md text-fg/70 hover:bg-hover hover:text-fg touch:size-11 touch:rounded-lg", className)}
    >
      {masked ? <EyeOff className="size-4 touch:size-5" /> : <Eye className="size-4 touch:size-5" />}
    </button>
  );
}

export interface PrimaryAction {
  label: string;
  icon: ReactNode;
  onClick: () => void;
  disabled?: boolean;
}

export function PageHeader({ title, subtitle, actions, primary }: { title: string; subtitle: ReactNode; actions?: ReactNode; primary?: PrimaryAction }) {
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 pb-4 md:flex md:flex-wrap md:items-end md:justify-between md:gap-3">
      <div className="contents md:block">
        <h1 className="font-serif text-[28px] leading-tight font-normal tracking-tight max-md:text-[32px]">{title}</h1>
        <p className="col-span-2 row-start-2 mt-0.5 text-body text-fg/70">{subtitle}</p>
      </div>
      {(actions || primary) && (
        <div className="flex items-center gap-2 md:flex-wrap">
          {actions}
          {primary && (
            <Button variant="primary" icon={primary.icon} onClick={primary.onClick} disabled={primary.disabled} className="max-md:hidden">
              {primary.label}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

export function Empty({ icon, title, text, action }: { icon?: ReactNode; title: string; text?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center gap-2 px-6 py-14 text-center">
      {icon && <div className="mb-1 text-muted">{icon}</div>}
      <p className="text-body font-medium">{title}</p>
      {text && <p className="max-w-sm text-body text-muted">{text}</p>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export function ErrorNote({ message }: { message: string }) {
  return (
    <div className="flex items-center gap-2 rounded-md border border-neg/30 bg-neg/8 px-3 py-2 text-body text-neg">
      <AlertCircle className="size-4 shrink-0" />
      <span data-selectable className="min-w-0 wrap-anywhere">{message}</span>
    </div>
  );
}

export function Placeholder({ className }: { className?: string }) {
  return <span aria-hidden className={cx("inline-block h-[0.8em] animate-pulse rounded bg-subtle align-middle", className)} />;
}

const WIDTHS = [52, 38, 64, 45, 58, 34, 49];

export function Skeleton({ rows = 5, height }: { rows?: number; height?: number }) {
  if (height) return <div aria-hidden className="skeleton-in animate-pulse rounded-md bg-subtle" style={{ height }} />;
  return (
    <div aria-hidden className="skeleton-in">
      <div className="animate-pulse">
        {Array.from({ length: rows }).map((_, i) => (
          <div key={i} className="flex items-center gap-3 border-b border-line px-4 py-3 last:border-0 touch:py-3.5">
            <span className="size-2 shrink-0 rounded-full bg-subtle" />
            <span className="flex min-w-0 flex-1 flex-col gap-2">
              <span className="h-3.5 rounded bg-subtle" style={{ width: `${WIDTHS[i % WIDTHS.length]}%` }} />
              <span className="h-3 w-20 rounded bg-subtle" />
            </span>
            <span className="h-3.5 w-16 shrink-0 rounded bg-subtle" />
          </div>
        ))}
      </div>
    </div>
  );
}

export function Tabs<T extends string>({
  items,
  value,
  onChange,
  actions,
}: {
  items: { value: T; label: string; count?: number }[];
  value: T;
  onChange: (v: T) => void;
  actions?: ReactNode;
}) {
  return (
    <div className="no-scrollbar overflow-x-auto">
    <div className="flex min-h-9 w-max min-w-full items-end gap-1 border-b border-line">
      {items.map((it) => (
        <button
          key={it.value}
          type="button"
          onClick={() => onChange(it.value)}
          className={cx(
            "-mb-px flex shrink-0 items-center gap-1.5 border-b-2 px-2.5 py-2 text-body touch:px-3.5 touch:py-3",
            value === it.value ? "border-fg font-medium text-fg" : "border-transparent text-fg/70 hover:text-fg",
          )}
        >
          {it.label}
          {it.count !== undefined && it.count > 0 && <span className="rounded bg-subtle px-1 text-2xs text-muted">{it.count}</span>}
        </button>
      ))}
      {actions && <div className="ml-auto flex items-center gap-2 pb-1">{actions}</div>}
    </div>
    </div>
  );
}

export function Segmented<T extends string>({ items, value, onChange }: { items: { value: T; label: string }[]; value: T; onChange: (v: T) => void }) {
  return (
    <div className="flex rounded-md border border-line bg-subtle p-0.5 text-xs shadow-[var(--field-shadow)]">
      {items.map((it) => (
        <button
          key={it.value}
          type="button"
          onClick={() => onChange(it.value)}
          className={cx("grow rounded px-2 py-0.5 touch:px-3 touch:py-1.5", value === it.value ? "raised bg-panel font-medium text-fg" : "text-muted hover:text-fg")}
        >
          {it.label}
        </button>
      ))}
    </div>
  );
}

export function Sheet({
  open,
  onClose,
  title,
  children,
  footer,
  wide,
  extraWide,
}: {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  wide?: boolean;
  extraWide?: boolean;
}) {
  const compact = useCompact();
  useEscape(open && !compact, onClose);
  useBackClose(open && !compact, onClose);
  const { visible, state } = usePresence(open);
  const content = useFrozen({ title, children, footer }, open);
  if (compact)
    return (
      <BottomSheet open={open} onClose={onClose} title={title} footer={footer}>
        {children}
      </BottomSheet>
    );
  if (!visible) return null;
  return createPortal(
    <div className="fixed inset-0 z-40 flex justify-end" data-state={state}>
      <div className="anim-overlay absolute inset-0 bg-overlay" onClick={onClose} />
      <aside
        role="dialog"
        aria-modal="true"
        className={cx("floating anim-sheet relative flex h-full w-full flex-col border-l border-line bg-panel", extraWide ? "max-w-[980px]" : wide ? "max-w-[820px]" : "max-w-[528px]")}
      >
        <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
          <h2 className="truncate text-title font-semibold">{content.title}</h2>
          <IconButton label={t("Close")} onClick={onClose}>
            <X className="size-4" />
          </IconButton>
        </header>
        <div className="flex-1 overflow-y-auto p-4">{content.children}</div>
        {content.footer && <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-line px-4 py-3">{content.footer}</footer>}
      </aside>
    </div>,
    document.body,
  );
}

export function Dialog({
  open,
  onClose,
  title,
  children,
  footer,
  wide,
}: {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  wide?: boolean;
}) {
  const compact = useCompact();
  useEscape(open && !compact, onClose);
  useBackClose(open && !compact, onClose);
  const { visible, state } = usePresence(open);
  const content = useFrozen({ title, children, footer }, open);
  if (compact)
    return (
      <BottomSheet open={open} onClose={onClose} title={title} footer={footer} layer="z-50">
        <div className="flex flex-col gap-4">{children}</div>
      </BottomSheet>
    );
  if (!visible) return null;
  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4" data-state={state}>
      <div className="anim-overlay absolute inset-0 bg-overlay backdrop-blur-sm" onClick={onClose} />
      <div role="dialog" aria-modal="true" className={cx("floating anim-dialog relative w-full rounded-xl border border-line bg-panel", wide ? "max-w-2xl" : "max-w-md")}>
        <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
          <h2 className="text-title font-semibold">{content.title}</h2>
          <IconButton label={t("Close")} onClick={onClose}>
            <X className="size-4" />
          </IconButton>
        </header>
        <div className="flex flex-col gap-4 p-4">{content.children}</div>
        {content.footer && <footer className="flex justify-end gap-2 border-t border-line px-4 py-3">{content.footer}</footer>}
      </div>
    </div>,
    document.body,
  );
}

interface ToastItem {
  id: number;
  kind: "success" | "warn" | "error";
  text: string;
}

const ToastContext = createContext<{ success: (t: string) => void; warn: (t: string) => void; error: (t: string) => void }>({
  success: () => {},
  warn: () => {},
  error: () => {},
});

export const NOTICE = "notice floating anim-toast flex items-center gap-2 rounded-lg border border-line bg-panel px-4 py-3 text-body touch:gap-3 touch:rounded-xl";

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const push = useCallback((kind: ToastItem["kind"], text: string) => {
    const id = Date.now() + Math.random();
    const single = Boolean(window.matchMedia?.(COMPACT_QUERY)?.matches);
    setItems((xs) => (single ? [{ id, kind, text }] : [...xs, { id, kind, text }]));
    setTimeout(() => setItems((xs) => xs.filter((x) => x.id !== id)), kind === "success" ? 3500 : 7000);
  }, []);
  useEffect(() => {
    const onRejection = (e: PromiseRejectionEvent) => push("error", errorMessage(e.reason));
    window.addEventListener("unhandledrejection", onRejection);
    return () => window.removeEventListener("unhandledrejection", onRejection);
  }, [push]);
  const value = { success: (t: string) => push("success", t), warn: (t: string) => push("warn", t), error: (t: string) => push("error", t) };
  return (
    <ToastContext.Provider value={value}>
      {children}
      <div
        className={cx(
          "pointer-events-none fixed inset-x-3 top-[calc(env(safe-area-inset-top)+0.5rem)] z-[60] flex flex-col gap-2 md:inset-x-auto md:top-auto md:right-4 md:bottom-4 md:w-[340px]",
          IS_MAC && "max-md:left-24",
        )}
        aria-live="polite"
      >
        {items.map((t) => (
          <div key={t.id} onClick={() => setItems((xs) => xs.filter((x) => x.id !== t.id))} className={cx(NOTICE, "pointer-events-auto")}>
            {t.kind === "success" ? <CheckCircle2 className="size-4 shrink-0 text-pos" /> : <AlertCircle className={cx("size-4 shrink-0", t.kind === "warn" ? "text-warn" : "text-neg")} />}
            <span data-selectable className="min-w-0 wrap-anywhere">{t.text}</span>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast() {
  return useContext(ToastContext);
}
