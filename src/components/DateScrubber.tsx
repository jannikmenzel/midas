import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { locale } from "../lib/i18n";
import { cx } from "./ui";

const HIDE_MS = 1200;

export function monthName(yyyyMm: string): string {
  const [y, m] = yyyyMm.split("-").map(Number);
  return new Date(y, m - 1, 15).toLocaleDateString(locale(), { month: "long", year: "numeric" });
}

export function monthsBetween(newest: string, oldest: string): string[] {
  const out: string[] = [];
  let [y, m] = newest.split("-").map(Number);
  const stop = oldest.slice(0, 7);
  for (let guard = 0; guard < 1200; guard++) {
    const key = `${y}-${String(m).padStart(2, "0")}`;
    out.push(key);
    if (key <= stop) break;
    m -= 1;
    if (m === 0) {
      m = 12;
      y -= 1;
    }
  }
  return out;
}

function topMonth(container: HTMLElement): string | null {
  const sections = container.querySelectorAll<HTMLElement>("[data-day]");
  if (!sections.length) return null;
  const top = container.getBoundingClientRect().top;
  let lo = 0;
  let hi = sections.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (sections[mid].getBoundingClientRect().bottom > top) hi = mid;
    else lo = mid + 1;
  }
  return sections[lo].dataset.day?.slice(0, 7) ?? null;
}

export function DateScrubber({ container, months, onJump }: { container: HTMLElement | null; months: string[]; onJump: (month: string) => void }) {
  const [current, setCurrent] = useState<string | null>(null);
  const [visible, setVisible] = useState(false);
  const [drag, setDrag] = useState<number | null>(null);
  const track = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>();

  useEffect(() => {
    if (!container) return;
    let frame = 0;
    const onScroll = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => setCurrent(topMonth(container)));
      setVisible(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setVisible(false), HIDE_MS);
    };
    container.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      container.removeEventListener("scroll", onScroll);
      cancelAnimationFrame(frame);
      clearTimeout(timer.current);
    };
  }, [container]);

  if (months.length < 2) return null;
  const last = months.length - 1;
  const index = drag ?? Math.max(0, months.indexOf(current ?? months[0]));
  const shown = visible || drag !== null;

  const at = (clientY: number) => {
    const rect = track.current?.getBoundingClientRect();
    if (!rect) return 0;
    return Math.round(Math.min(1, Math.max(0, (clientY - rect.top) / rect.height)) * last);
  };
  const start = (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    clearTimeout(timer.current);
    setDrag(at(e.clientY));
  };
  const move = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (drag !== null) setDrag(at(e.clientY));
  };
  const end = () => {
    if (drag === null) return;
    onJump(months[drag]);
    setDrag(null);
    timer.current = setTimeout(() => setVisible(false), HIDE_MS);
  };

  return (
    <div
      ref={track}
      aria-hidden
      className={cx(
        "pointer-events-none fixed top-20 right-1 bottom-[calc(6rem+env(safe-area-inset-bottom))] z-20 w-10 transition-opacity duration-200 md:hidden",
        shown ? "opacity-100" : "opacity-0",
      )}
    >
      <div
        onPointerDown={start}
        onPointerMove={move}
        onPointerUp={end}
        onPointerCancel={end}
        className={cx("absolute right-0 flex h-12 w-10 -translate-y-1/2 touch-none items-center justify-end", shown && "pointer-events-auto")}
        style={{ top: `${(index / last) * 100}%` }}
      >
        <span className={cx("h-10 w-1.5 rounded-full transition-colors", drag !== null ? "bg-fg" : "bg-fg/40")} />
        <span
          className={cx(
            "glass absolute right-6 rounded-full border px-3 py-1.5 text-body font-medium whitespace-nowrap shadow-[var(--raised-shadow)]",
            drag === null && "text-fg/80",
          )}
        >
          {monthName(months[index])}
        </span>
      </div>
    </div>
  );
}
