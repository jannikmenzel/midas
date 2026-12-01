import {
  Children,
  Fragment,
  isValidElement,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ChangeEvent,
  type InputHTMLAttributes,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from "react";
import { createPortal } from "react-dom";
import { CalendarDays, Check, ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { compactIban, date as formatDate, iban } from "../lib/format";
import { lang, locale, t } from "../lib/i18n";
import { isTouch, useCompact } from "../lib/platform";

import { BottomSheet } from "./overlay";
import { CategoryDot, cx, fieldWidth, FIELD, Input } from "./ui-base";

const pad = (n: number) => String(n).padStart(2, "0");
const isoOf = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

function parseDate(text: string): string | null {
  const s = text.trim();
  let m = s.match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/);
  const [y, mo, d] = m ? [+m[1], +m[2], +m[3]] : (m = s.match(/^(\d{1,2})[./](\d{1,2})[./](\d{2}|\d{4})$/)) ? [+m[3] < 100 ? 2000 + +m[3] : +m[3], +m[2], +m[1]] : [0, 0, 0];
  const date = new Date(y, mo - 1, d);
  return y && date.getMonth() === mo - 1 && date.getDate() === d ? isoOf(date) : null;
}

export function useFloatingPanel(height: number, width: number, title?: string) {
  const [pos, setPos] = useState<{ top?: number; bottom?: number; left: number; width: number } | null>(null);
  const anchor = useRef<HTMLDivElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  const compact = useCompact();
  const [heading, setHeading] = useState(title);
  const open = pos !== null;

  const show = () => {
    if (!anchor.current) return;
    if (compact) {
      setHeading(title ?? anchor.current.closest("label")?.querySelector("span")?.textContent ?? undefined);
      return setPos({ left: 0, width: 0 });
    }
    const r = anchor.current.getBoundingClientRect();
    const w = Math.max(width, r.width);
    const alignRight = r.left + r.width / 2 > window.innerWidth / 2;
    const left = Math.max(8, Math.min(alignRight ? r.right - w : r.left, window.innerWidth - w - 8));
    const above = r.bottom + height + 8 > window.innerHeight && r.top > window.innerHeight - r.bottom;
    setPos(above ? { bottom: window.innerHeight - r.top + 4, left, width: w } : { top: r.bottom + 4, left, width: w });
  };
  const hide = () => setPos(null);

  useEffect(() => {
    if (!open || compact) return;
    const onDown = (e: MouseEvent) => {
      if (!anchor.current?.contains(e.target as Node) && !popup.current?.contains(e.target as Node)) hide();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      hide();
    };
    const onScroll = (e: Event) => !popup.current?.contains(e.target as Node) && hide();
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [open, compact]);

  const panel = (children: ReactNode, className?: string) =>
    compact ? (
      <BottomSheet open={open} onClose={hide} title={heading} panelRef={popup} layer="z-[100]" bodyClassName={cx("flex flex-col", className)}>
        {children}
      </BottomSheet>
    ) : (
    pos &&
    createPortal(
      <div
        ref={popup}
        style={{ top: pos.top, bottom: pos.bottom, left: pos.left, width: pos.width, maxHeight: (pos.top !== undefined ? window.innerHeight - pos.top : window.innerHeight - pos.bottom!) - 8 }}
        className={cx("floating anim-pop fixed z-[100] flex flex-col overflow-auto rounded-lg border border-line bg-panel", pos.bottom !== undefined && "anim-pop-up origin-bottom", className)}
        onMouseDown={(e) => e.preventDefault()}
      >
        {children}
      </div>,
      document.body,
    )
    );

  return { open, show, hide, anchor, popup, panel, compact };
}

export function DateInput({
  value,
  onChange,
  min,
  disabled,
  autoFocus,
  className,
  "aria-label": ariaLabel,
}: {
  value: string;
  onChange: (iso: string) => void;
  min?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  className?: string;
  "aria-label"?: string;
}) {
  const [text, setText] = useState(value ? formatDate(value) : "");
  const [month, setMonth] = useState(() => (value ? new Date(`${value.slice(0, 7)}-01T00:00`) : new Date()));
  const popover = useFloatingPanel(360, 320, ariaLabel);
  const touch = isTouch();
  const swipe = useRef<number | null>(null);

  useEffect(() => setText(value ? formatDate(value) : ""), [value]);

  const show = () => {
    if (disabled) return;
    setMonth(value ? new Date(`${value.slice(0, 7)}-01T00:00`) : new Date());
    popover.show();
  };

  const commit = () => {
    if (!text.trim()) return value && onChange("");
    const iso = parseDate(text);
    if (iso && iso !== value) onChange(iso);
    else setText(value ? formatDate(value) : "");
  };
  const pick = (iso: string) => {
    onChange(iso);
    popover.hide();
  };

  const today = isoOf(new Date());
  const first = new Date(month.getFullYear(), month.getMonth(), 1);
  const offset = (first.getDay() + 6) % 7;
  const days = Array.from({ length: 42 }, (_, i) => new Date(month.getFullYear(), month.getMonth(), 1 - offset + i));
  const weekdays = Array.from({ length: 7 }, (_, i) => new Date(2024, 0, 1 + i).toLocaleDateString(locale(), { weekday: "short" }).replace(".", ""));
  const shift = (n: number) => setMonth(new Date(month.getFullYear(), month.getMonth() + n, 1));

  return (
    <div ref={popover.anchor} className={cx("relative", fieldWidth(className), className)}>
      <input
        className={cx(FIELD, "h-8 w-full pr-8 touch:h-11 touch:cursor-pointer")}
        value={text}
        placeholder={lang() === "de" ? "TT.MM.JJJJ" : "DD/MM/YYYY"}
        aria-label={ariaLabel}
        aria-haspopup="dialog"
        disabled={disabled}
        autoFocus={autoFocus && !touch}
        readOnly={touch}
        inputMode={touch ? "none" : undefined}
        onChange={(e) => setText(e.target.value)}
        onFocus={show}
        onClick={() => !popover.open && show()}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            commit();
            popover.hide();
          }
        }}
      />
      <CalendarDays className="pointer-events-none absolute top-1/2 right-2.5 size-4 -translate-y-1/2 text-muted" />
      {popover.panel(
        <>
            <div className="mb-2 flex items-center justify-between">
              <button type="button" onClick={() => shift(-1)} aria-label={t("Previous month")} className="rounded-md p-1.5 text-muted hover:bg-subtle hover:text-fg touch:p-3">
                <ChevronLeft className="size-4 touch:size-5" />
              </button>
              <span className="text-sm font-medium">{month.toLocaleDateString(locale(), { month: "long", year: "numeric" })}</span>
              <button type="button" onClick={() => shift(1)} aria-label={t("Next month")} className="rounded-md p-1.5 text-muted hover:bg-subtle hover:text-fg touch:p-3">
                <ChevronRight className="size-4 touch:size-5" />
              </button>
            </div>
            <div
              className="grid touch-pan-y grid-cols-7 gap-0.5 text-center"
              onPointerDown={(e) => (swipe.current = e.pointerType === "touch" ? e.clientX : null)}
              onPointerUp={(e) => {
                const dx = swipe.current === null ? 0 : e.clientX - swipe.current;
                swipe.current = null;
                if (Math.abs(dx) > 48) shift(dx < 0 ? 1 : -1);
              }}
            >
              {weekdays.map((w) => (
                <div key={w} className="pb-1 text-2xs text-muted">
                  {w}
                </div>
              ))}
              {days.map((d) => {
                const iso = isoOf(d);
                const outside = d.getMonth() !== month.getMonth();
                const blocked = !!min && iso < min;
                return (
                  <button
                    key={iso}
                    type="button"
                    disabled={blocked}
                    onClick={() => pick(iso)}
                    className={cx(
                      "tabular-nums h-10 rounded-md text-body touch:h-12 touch:rounded-full",
                      iso === value ? "bg-accent font-medium text-accent-fg" : "hover:bg-subtle",
                      iso === today && iso !== value && "font-semibold ring-1 ring-line ring-inset",
                      outside && iso !== value && "text-muted",
                      blocked && "opacity-30 hover:bg-transparent",
                    )}
                  >
                    {d.getDate()}
                  </button>
                );
              })}
            </div>
            <div className="mt-2 flex justify-between border-t border-line pt-2">
              <button type="button" onClick={() => pick(today)} disabled={!!min && today < min} className="rounded-md px-2 py-1 text-xs hover:bg-subtle disabled:opacity-40 touch:px-4 touch:py-3 touch:font-medium">
                {t("Today")}
              </button>
              {value && (
                <button type="button" onClick={() => pick("")} className="rounded-md px-2 py-1 text-xs text-muted hover:bg-subtle hover:text-fg touch:px-4 touch:py-3">
                  {t("Clear")}
                </button>
              )}
            </div>
        </>,
        "p-3",
      )}
    </div>
  );
}

export interface PickOption {
  value: string;
  label: string;
  description?: string | null;
  trailing?: string | null;
  color?: string | null;
  icon?: ReactNode;
}

export function PickSelect({
  value,
  onChange,
  options,
  placeholder,
  disabled,
  className,
  icon,
  "aria-label": ariaLabel,
}: {
  value: string;
  onChange: (value: string) => void;
  options: PickOption[];
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  icon?: ReactNode;
  "aria-label"?: string;
}) {
  const popover = useFloatingPanel(Math.min(360, options.length * 44 + 56), 280, ariaLabel ?? placeholder);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const list = useRef<HTMLUListElement>(null);
  const selected = options.find((o) => o.value === value);
  const q = query.trim().toLowerCase();
  const shown = q ? options.filter((o) => `${o.label} ${o.description ?? ""}`.toLowerCase().includes(q)) : options;
  const filter = options.length > 8;

  const open = () => {
    if (disabled) return;
    setQuery("");
    setActive(Math.max(0, options.findIndex((o) => o.value === value)));
    popover.show();
  };
  const pick = (v: string) => {
    if (v !== value) onChange(v);
    popover.hide();
  };
  const onKey = (e: ReactKeyboardEvent) => {
    if (!popover.open) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
        e.preventDefault();
        open();
      }
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = Math.max(0, Math.min(shown.length - 1, active + (e.key === "ArrowDown" ? 1 : -1)));
      setActive(next);
      list.current?.children[next]?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && shown[active]) {
      e.preventDefault();
      pick(shown[active].value);
    }
  };

  const own = (className ?? "").split(/\s+/).filter((c) => /^(h-|text-)/.test(c));
  const outer = (className ?? "").split(/\s+/).filter((c) => c && !own.includes(c)).join(" ");
  return (
    <div ref={popover.anchor} className={cx("relative", !icon && fieldWidth(outer), outer)}>
      {icon ? (
        <button
          type="button"
          disabled={disabled}
          aria-label={ariaLabel ?? placeholder}
          title={selected ? `${ariaLabel ?? placeholder}: ${selected.label}` : (ariaLabel ?? placeholder)}
          aria-haspopup="listbox"
          aria-expanded={popover.open}
          onClick={() => (popover.open ? popover.hide() : open())}
          onKeyDown={onKey}
          className={cx(
            "inline-flex size-8 items-center justify-center rounded-md hover:bg-hover hover:text-fg touch:size-11 touch:rounded-lg",
            popover.open ? "bg-hover text-fg" : "text-fg/70",
          )}
        >
          {icon}
        </button>
      ) : (
        <button
          type="button"
          disabled={disabled}
          aria-label={ariaLabel}
          aria-haspopup="listbox"
          aria-expanded={popover.open}
          onClick={() => (popover.open ? popover.hide() : open())}
          onKeyDown={onKey}
          className={cx(FIELD, "flex w-full items-center gap-2 pr-8 text-left", !own.some((c) => c.startsWith("h-")) && "h-8 touch:h-11", popover.open && "border-muted", ...own)}
        >
          {selected?.color && <CategoryDot color={selected.color} />}
          <span className={cx("truncate", !selected && "text-muted")}>{selected?.label ?? placeholder ?? ""}</span>
        </button>
      )}
      {!icon && <ChevronDown className="pointer-events-none absolute top-1/2 right-2.5 size-4 -translate-y-1/2 text-muted" />}
      {popover.panel(
        <>
          {filter && (
            <div className="border-b border-line p-2">
              <input
                autoFocus={!popover.compact}
                enterKeyHint="search"
                value={query}
                onChange={(e) => {
                  setQuery(e.target.value);
                  setActive(0);
                }}
                onKeyDown={onKey}
                placeholder={t("Search…")}
                className={cx(FIELD, "h-8 w-full touch:h-11")}
              />
            </div>
          )}
          <ul ref={list} role="listbox" className="min-h-0 flex-1 overflow-y-auto p-1 md:max-h-80 touch:px-2">
            {shown.length === 0 && <li className="px-3 py-2 text-body text-muted">{t("No results")}</li>}
            {shown.map((o, i) => (
              <li key={o.value} role="option" aria-selected={o.value === value}>
                <button
                  type="button"
                  onClick={() => pick(o.value)}
                  onMouseEnter={() => setActive(i)}
                  className={cx("flex w-full items-center gap-2.5 rounded-md px-2.5 py-2 text-left touch:min-h-12 touch:gap-3 touch:rounded-lg touch:px-3", i === active && !popover.compact && "bg-subtle", popover.compact && "active:bg-subtle")}
                >
                  {o.color !== undefined && <CategoryDot color={o.color} className="size-2.5" />}
                  {o.icon}
                  <span className="min-w-0 flex-1">
                    <span className={cx("block truncate text-body", o.value === value && "font-medium")}>{o.label}</span>
                    {o.description && <span className="block truncate text-xs text-muted">{o.description}</span>}
                  </span>
                  {o.trailing && <span className="tabular ml-auto shrink-0 text-xs text-muted">{o.trailing}</span>}
                  {o.value === value && <Check className="size-4 shrink-0 text-fg" />}
                </button>
              </li>
            ))}
          </ul>
        </>,
      )}
    </div>
  );
}

export function IbanInput({ value, onChange, ...rest }: Omit<InputHTMLAttributes<HTMLInputElement>, "value" | "onChange"> & { value: string; onChange: (compact: string) => void }) {
  const change = (e: ChangeEvent<HTMLInputElement>) => {
    const el = e.target;
    const before = compactIban(el.value.slice(0, el.selectionStart ?? el.value.length)).length;
    const next = iban(el.value);
    onChange(compactIban(next));
    let pos = 0;
    for (let seen = 0; pos < next.length && seen < before; pos++) if (next[pos] !== " ") seen++;
    requestAnimationFrame(() => {
      if (document.activeElement === el) el.setSelectionRange(pos, pos);
    });
  };
  return <Input {...rest} value={iban(value)} onChange={change} autoCapitalize="characters" autoComplete="off" spellCheck={false} />;
}

function fit(el: HTMLTextAreaElement) {
  if (!el.scrollHeight) return;
  el.style.height = "auto";
  el.style.height = `${el.scrollHeight + el.offsetHeight - el.clientHeight}px`;
}

export function Textarea({ className, value, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    if (ref.current) fit(ref.current);
  }, [value]);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => fit(el));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return <textarea ref={ref} rows={2} className={cx(FIELD, fieldWidth(className), "resize-none overflow-hidden py-1.5 leading-relaxed", className)} value={value} {...rest} />;
}

function textOf(node: ReactNode): string {
  if (node === null || node === undefined || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (isValidElement<{ children?: ReactNode }>(node)) return textOf(node.props.children);
  return "";
}

function optionsOf(children: ReactNode): PickOption[] {
  const out: PickOption[] = [];
  Children.forEach(children, (child) => {
    if (!isValidElement<{ value?: string | number; children?: ReactNode }>(child)) return;
    if (child.type === Fragment) return out.push(...optionsOf(child.props.children));
    if (child.type !== "option") return;
    const label = textOf(child.props.children);
    out.push({ value: String(child.props.value ?? label), label });
  });
  return out;
}

export function Select({ className, children, value, onChange, disabled, "aria-label": ariaLabel }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <PickSelect
      value={String(value ?? "")}
      options={optionsOf(children)}
      onChange={(v) => onChange?.({ target: { value: v }, currentTarget: { value: v } } as unknown as ChangeEvent<HTMLSelectElement>)}
      disabled={disabled}
      className={className}
      aria-label={ariaLabel}
    />
  );
}

const CURRENCIES = ["EUR", "USD", "GBP", "CHF"];

export function CurrencySelect({ children, ...rest }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <Select {...rest}>
      {children}
      {CURRENCIES.map((c) => (
        <option key={c}>{c}</option>
      ))}
    </Select>
  );
}
