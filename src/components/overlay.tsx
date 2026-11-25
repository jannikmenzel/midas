import { useEffect, useRef, useState, type MutableRefObject, type PointerEvent as ReactPointerEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { X } from "lucide-react";
import { t } from "../lib/i18n";
import { closeOverlay, openOverlay } from "../lib/history";
import { cx, IconButton } from "./ui-base";

const EXIT_MS = 200;

export type PresenceState = "pre" | "open" | "closed";

export function usePresence(open: boolean): { visible: boolean; state: PresenceState } {
  const [mounted, setMounted] = useState(open);
  const [entered, setEntered] = useState(false);
  useEffect(() => {
    if (open) {
      setMounted(true);
      let inner = 0;
      const outer = requestAnimationFrame(() => {
        inner = requestAnimationFrame(() => setEntered(true));
      });
      return () => {
        cancelAnimationFrame(outer);
        cancelAnimationFrame(inner);
      };
    }
    setEntered(false);
    const timer = setTimeout(() => setMounted(false), EXIT_MS);
    return () => clearTimeout(timer);
  }, [open]);
  return { visible: open || mounted, state: !open ? "closed" : entered ? "open" : "pre" };
}

export function useFrozen<T>(value: T, live: boolean): T {
  const ref = useRef(value);
  if (live) ref.current = value;
  return ref.current;
}

const escapeStack: symbol[] = [];

export function useEscape(open: boolean, onClose: () => void) {
  const latest = useRef(onClose);
  latest.current = onClose;
  useEffect(() => {
    if (!open) return;
    const id = Symbol();
    escapeStack.push(id);
    const handler = (e: KeyboardEvent) => e.key === "Escape" && escapeStack[escapeStack.length - 1] === id && latest.current();
    window.addEventListener("keydown", handler);
    return () => {
      window.removeEventListener("keydown", handler);
      escapeStack.splice(escapeStack.indexOf(id), 1);
    };
  }, [open]);
}

export function useBackClose(open: boolean, onClose: () => void) {
  const latest = useRef(onClose);
  latest.current = onClose;
  useEffect(() => {
    if (!open) return;
    const token = openOverlay(() => latest.current());
    return () => closeOverlay(token);
  }, [open]);
}

const SETTLE = "transform 240ms cubic-bezier(0.32, 0.72, 0, 1)";

function useDragDismiss(onClose: () => void) {
  const panel = useRef<HTMLDivElement | null>(null);
  const drag = useRef<{ y: number; at: number; id: number } | null>(null);
  const move = (dy: number, settle: boolean) => {
    const el = panel.current;
    if (!el) return;
    el.style.transition = settle ? SETTLE : "none";
    el.style.transform = dy > 0 ? `translateY(${dy}px)` : "";
  };
  const handlers = {
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
      drag.current = { y: e.clientY, at: performance.now(), id: e.pointerId };
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      const d = drag.current;
      if (d && d.id === e.pointerId) move(Math.max(0, e.clientY - d.y), false);
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => {
      const d = drag.current;
      if (!d) return;
      drag.current = null;
      const dy = Math.max(0, e.clientY - d.y);
      const speed = dy / Math.max(1, performance.now() - d.at);
      if (dy > 96 || (dy > 24 && speed > 0.6)) onClose();
      else move(0, true);
    },
    onPointerCancel: () => {
      drag.current = null;
      move(0, true);
    },
  };
  return { panel, handlers };
}

export function BottomSheet({
  open,
  onClose,
  title,
  children,
  footer,
  panelRef,
  bodyClassName = "px-4 pb-4",
  layer = "z-40",
}: {
  open: boolean;
  onClose: () => void;
  title?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  panelRef?: RefObject<HTMLDivElement>;
  bodyClassName?: string;
  layer?: string;
}) {
  useEscape(open, onClose);
  useBackClose(open, onClose);
  const { visible, state } = usePresence(open);
  const content = useFrozen({ title, children, footer }, open);
  const { panel, handlers } = useDragDismiss(onClose);
  if (!visible) return null;
  return createPortal(
    <div className={cx("fixed inset-0 flex flex-col justify-end pb-[var(--kb,0px)]", layer)} data-state={state}>
      <div className="anim-overlay absolute inset-0 bg-overlay" onClick={onClose} />
      <div
        ref={(el) => {
          panel.current = el;
          if (panelRef) (panelRef as MutableRefObject<HTMLDivElement | null>).current = el;
        }}
        role="dialog"
        aria-modal="true"
        aria-label={typeof content.title === "string" ? content.title : undefined}
        className="floating anim-rise relative flex max-h-[calc(100dvh-var(--kb,0px)-env(safe-area-inset-top)-1.5rem)] flex-col rounded-t-2xl border-t border-line bg-panel"
      >
        <header {...handlers} className="shrink-0 cursor-grab touch-none select-none active:cursor-grabbing">
          <span aria-hidden className="mx-auto mt-2 block h-1 w-10 rounded-full bg-fg/15" />
          {content.title ? (
            <div className="flex min-h-12 items-center justify-between gap-2 pr-2 pl-4">
              <h2 className="truncate text-title font-semibold">{content.title}</h2>
              <IconButton label={t("Close")} onClick={onClose}>
                <X className="size-5" />
              </IconButton>
            </div>
          ) : (
            <div className="h-3" />
          )}
        </header>
        <div className={cx("min-h-0 flex-1 overflow-y-auto overscroll-contain", bodyClassName)}>{content.children}</div>
        {content.footer ? (
          <footer className="flex shrink-0 items-center gap-2 border-t border-line px-4 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] [&>:last-child]:flex-1">{content.footer}</footer>
        ) : (
          <div aria-hidden className="h-[env(safe-area-inset-bottom)] shrink-0" />
        )}
      </div>
    </div>,
    document.body,
  );
}
