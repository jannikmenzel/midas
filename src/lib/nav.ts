import { createContext, useContext } from "react";
import type { RouteParams, Theme } from "@mid/ui";
import type { Settings } from "./api";

export type Route = "overview" | "statistics" | "transactions" | "contracts" | "wealth" | "settings";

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
