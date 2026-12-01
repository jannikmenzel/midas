import { useEffect, useState, type CSSProperties } from "react";
import { Loader2 } from "lucide-react";
import { isDesktop } from "../lib/platform";
import { cx } from "./ui";

type Entry = { key: string; text: string; title: string };

let entries: Entry[] = [];
const listeners = new Set<() => void>();

export function setSyncStatus(key: string, text: string | null, title = text ?? "") {
  const known = entries.some((e) => e.key === key);
  if (!text) entries = entries.filter((e) => e.key !== key);
  else entries = known ? entries.map((e) => (e.key === key ? { key, text, title } : e)) : [...entries, { key, text, title }];
  listeners.forEach((listener) => listener());
}

function useEntries() {
  const [list, setList] = useState(entries);
  useEffect(() => {
    const update = () => setList(entries);
    listeners.add(update);
    update();
    return () => {
      listeners.delete(update);
    };
  }, []);
  return list;
}

function useNavItemBounds() {
  const [bounds, setBounds] = useState<{ left: number; width: number } | null>(null);
  useEffect(() => {
    const navItem = document.querySelector<HTMLElement>("[data-sync-rail] nav button");
    if (!navItem) return;
    const measure = () => {
      if (!isDesktop()) return setBounds(null);
      const { left, width } = navItem.getBoundingClientRect();
      setBounds(width ? { left, width } : null);
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(navItem);
    window.addEventListener("resize", measure);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, []);
  return bounds;
}

export function SyncStatusDock() {
  const list = useEntries();
  const bounds = useNavItemBounds();
  if (!list.length) return null;
  return (
    <div
      style={bounds ? ({ "--sync-nav-item-left": `${bounds.left}px`, "--sync-nav-item-width": `${bounds.width}px` } as CSSProperties) : undefined}
      className={cx(
        "fixed top-[calc(env(safe-area-inset-top)+0.5rem)] left-1/2 z-[55] flex max-w-[calc(100vw-2rem)] -translate-x-1/2 flex-col gap-2 md:top-auto md:bottom-16 md:translate-x-0",
        bounds ? "md:left-[var(--sync-nav-item-left)] md:w-[var(--sync-nav-item-width)]" : "md:left-2",
      )}
    >
      {list.map((entry) => (
        <div key={entry.key} role="status" className="floating anim-toast flex items-center gap-2 rounded-lg border border-line bg-panel px-3 py-2 text-xs">
          <Loader2 className="size-3.5 shrink-0 animate-spin text-muted" />
          <span className="min-w-0 truncate" title={entry.title}>
            {entry.text}
          </span>
        </div>
      ))}
    </div>
  );
}
