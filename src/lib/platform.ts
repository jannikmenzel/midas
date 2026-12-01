import { useEffect, useState } from "react";

export const IS_MAC = navigator.userAgent.includes("Mac");

export const keys = (mac: string, other: string) => (IS_MAC ? mac : other);

export const COMPACT_QUERY = "(max-width: 1023.98px)";
export const DESKTOP_QUERY = "(min-width: 768px)";
export const TOUCH_QUERY = "(hover: none) and (pointer: coarse)";

const matches = (query: string) => Boolean(window.matchMedia?.(query)?.matches);

export const isTouch = () => matches(TOUCH_QUERY);

export const isDesktop = () => matches(DESKTOP_QUERY);

export const showKeyboard = () => (window as { MidasAndroid?: { showKeyboard: () => void } }).MidasAndroid?.showKeyboard();

export function useMedia(query: string): boolean {
  const [value, setValue] = useState(() => matches(query));
  useEffect(() => {
    const mq = window.matchMedia?.(query);
    if (!mq?.addEventListener) return;
    const onChange = () => setValue(mq.matches);
    onChange();
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [query]);
  return value;
}

export const useCompact = () => useMedia(COMPACT_QUERY);

export const useDesktop = () => useMedia(DESKTOP_QUERY);
