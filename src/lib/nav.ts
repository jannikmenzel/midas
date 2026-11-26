import { createContext, useContext, useEffect, useRef } from "react";
import type { Release, Settings } from "./api";

export type Route = "overview" | "statistics" | "transactions" | "contracts" | "wealth" | "settings";
export type RouteParams = Record<string, string>;
export type Theme = "system" | "light" | "dark";

interface AppContextValue {
  route: Route;
  params: RouteParams;
  go: (route: Route, params?: RouteParams) => void;
  settings: Settings;
  reloadSettings: () => Promise<void>;
  theme: Theme;
  setTheme: (theme: Theme) => void;
  openSearch: () => void;
}

export const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error("useApp outside AppContext");
  return ctx;
}

const DATA_CHANGED = "midas:data-changed";

export const UPDATE_EVENT = "midas:update-checked";
export function notifyUpdateChecked(release: Release | null) {
  window.dispatchEvent(new CustomEvent(UPDATE_EVENT, { detail: release }));
}

export function dataChanged() {
  window.dispatchEvent(new Event(DATA_CHANGED));
}

export function useDataChanged(onChange: () => void) {
  const latest = useRef(onChange);
  latest.current = onChange;
  useEffect(() => {
    const handler = () => latest.current();
    window.addEventListener(DATA_CHANGED, handler);
    return () => window.removeEventListener(DATA_CHANGED, handler);
  }, []);
}
