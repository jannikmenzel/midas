import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { ArrowLeftRight, ChartColumn, Landmark, LayoutDashboard, Plus, Repeat, Search, Settings as SettingsIcon, Upload, type LucideIcon } from "lucide-react";
import { api, errorMessage, type Settings } from "./lib/api";
import { AppContext, dataChanged, useDataChanged, type Route, type RouteParams, type Theme } from "./lib/nav";
import { cx, ErrorNote, PrivacyToggle, Sheet, useToast } from "./components/ui";
import { isLang, lang, setLang, t } from "./lib/i18n";
import { dismissSplash } from "./lib/splash";
import { isMasked, usePrivacy } from "./lib/privacy";
import { IS_MAC, isDesktop, isTouch, keys } from "./lib/platform";
import { afterBack, navigateTo, startHistory } from "./lib/history";
import { prefetch } from "./lib/hooks";
import { afterFirstSync, useAutoSync } from "./lib/sync";
import { laterQueries, startQueries, syncableBanks } from "./lib/queries";
import { CommandPalette } from "./components/CommandPalette";
import { LockScreen, PIN_CHANGED } from "./components/LockScreen";
import { SyncConflict } from "./components/SyncConflict";
import { BankSyncHost, requestAllBankSync, useBankAutoSync } from "./components/BankSync";
import { useWealthfolioAutoSync } from "./components/Wealthfolio";
import { SyncStatusDock } from "./components/SyncStatus";
import { UpdateHint, useInstalledNotice, useUpdate } from "./components/Update";
import Overview from "./pages/Overview";
import Statistics from "./pages/Statistics";
import Transactions from "./pages/Transactions";
import Contracts from "./pages/Contracts";
import Wealth from "./pages/Wealth";
import SettingsPage from "./pages/Settings";

const NAV: { route: Route; label: string; icon: LucideIcon }[] = [
  { route: "overview", label: t("Overview"), icon: LayoutDashboard },
  { route: "transactions", label: t("Transactions"), icon: ArrowLeftRight },
  { route: "contracts", label: t("Contracts"), icon: Repeat },
  { route: "wealth", label: t("Wealth"), icon: Landmark },
  { route: "settings", label: t("Settings"), icon: SettingsIcon },
];

const RAIL = [...NAV.slice(0, 4), { route: "statistics" as const, label: t("Statistics"), icon: ChartColumn }];

const tabFor = (route: Route): Route => (route === "statistics" ? "overview" : route);

const ADD: { label: string; icon: LucideIcon; params: RouteParams }[] = [
  { label: t("New transaction"), icon: Plus, params: { new: "1" } },
  { label: t("Import bank statement"), icon: Upload, params: { import: "1" } },
];

const ONE_SHOT = new Set(["new", "import", "open", "draft", "review"]);

const lasting = (params: RouteParams): RouteParams => Object.fromEntries(Object.entries(params).filter(([k]) => !ONE_SHOT.has(k)));

const DARK_QUERY = "(prefers-color-scheme: dark)";

function readTheme(): Theme {
  try {
    const stored = localStorage.getItem("theme");
    return stored === "light" || stored === "dark" ? stored : "system";
  } catch {
    return "system";
  }
}

function NavButton({ active, onClick, icon, label }: { active: boolean; onClick: () => void; icon: ReactNode; label: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={cx(
        "flex h-8 w-full items-center gap-2.5 rounded-md border px-2.5 text-body whitespace-nowrap transition-colors duration-150 touch:h-11",
        active ? "nav-active font-medium text-fg" : "border-transparent text-fg/70 hover:bg-hover hover:text-fg",
      )}
    >
      {icon}
      {label}
    </button>
  );
}

export default function App() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [warm, setWarm] = useState(false);
  const [route, setRoute] = useState<Route>("overview");
  const [params, setParams] = useState<RouteParams>({});
  const [visit, setVisit] = useState(0);
  const [theme, setThemeState] = useState<Theme>(readTheme);
  const [systemDark, setSystemDark] = useState(() => window.matchMedia(DARK_QUERY).matches);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [locked, setLocked] = useState<boolean | null>(null);
  const pinOn = useRef(false);
  const [splashGone, setSplashGone] = useState(false);
  const [, setMasked] = usePrivacy();
  const mainRef = useRef<HTMLElement>(null);
  const [pullDistance, setPullDistance] = useState(0);
  const [canSync, setCanSync] = useState(false);
  const toast = useToast();
  const toastRef = useRef(toast);
  toastRef.current = toast;
  const update = useUpdate();
  useInstalledNotice(update.current);
  const dark = theme === "dark" || (theme === "system" && systemDark);

  const reloadSettings = useCallback(async () => {
    try {
      const loaded = await api.getSettings();
      if (isLang(loaded.language) && loaded.language !== lang()) return setLang(loaded.language);
      setSettings(loaded);
    } catch (e) {
      setLoadError(errorMessage(e));
    }
  }, []);

  useEffect(() => {
    reloadSettings();
  }, [reloadSettings]);

  useAutoSync(reloadSettings);

  useBankAutoSync(Boolean(settings) && locked === false);
  useWealthfolioAutoSync(Boolean(settings) && locked === false);

  const quotesOn = Boolean(settings?.quotes_enabled);
  const quotesAsked = useRef(false);
  useEffect(() => {
    if (!quotesOn || quotesAsked.current) return;
    quotesAsked.current = true;
    afterFirstSync()
      .then(() => api.refreshQuotes())
      .then(() => {
        dataChanged();
        reloadSettings();
      })
      .catch(() => {});
  }, [quotesOn, reloadSettings]);

  useEffect(() => {
    api
      .pinEnabled()
      .then((on) => {
        pinOn.current = on === true;
        setLocked(on === true);
      })
      .catch(() => setLocked(false));
    const changed = (e: Event) => {
      pinOn.current = (e as CustomEvent<boolean>).detail;
    };
    window.addEventListener(PIN_CHANGED, changed);
    const lock = listen("app-lock", () => {
      if (pinOn.current) setLocked(true);
    });
    return () => {
      window.removeEventListener(PIN_CHANGED, changed);
      lock.then((stop) => stop());
    };
  }, []);

  const lockKnown = locked !== null;

  const ready = Boolean(settings);
  const appVisible = Boolean(settings && warm && locked === false);
  const checkSync = useCallback(() => {
    if (!appVisible) return setCanSync(false);
    syncableBanks()
      .then((banks) => setCanSync(banks.length > 0))
      .catch(() => setCanSync(false));
  }, [appVisible]);
  useEffect(checkSync, [checkSync]);
  useDataChanged(checkSync);
  useEffect(() => {
    if (!ready) return;
    if (isTouch()) return setWarm(true);
    let live = true;
    Promise.race([prefetch(startQueries()), new Promise((resolve) => setTimeout(resolve, 1500))]).then(() => {
      if (live) setWarm(true);
    });
    return () => {
      live = false;
    };
  }, [ready]);

  useEffect(() => {
    const main = mainRef.current;
    if (!canSync || !main || route !== "overview") {
      setPullDistance(0);
      return;
    }

    let start: { x: number; y: number } | null = null;
    let distance = 0;
    const reset = () => {
      start = null;
      distance = 0;
      setPullDistance(0);
    };
    const touchStart = (event: TouchEvent) => {
      reset();
      const target = event.target;
      if (
        isDesktop() ||
        main.scrollTop > 0 ||
        event.touches.length !== 1 ||
        (target instanceof Element && target.closest("button, a, input, textarea, select, [role='button']"))
      )
        return;
      start = { x: event.touches[0].clientX, y: event.touches[0].clientY };
    };
    const touchMove = (event: TouchEvent) => {
      if (!start || main.scrollTop > 0 || event.touches.length !== 1) return;
      const dx = event.touches[0].clientX - start.x;
      const dy = event.touches[0].clientY - start.y;
      if (Math.abs(dx) > Math.abs(dy)) return reset();
      if (dy > 0) {
        event.preventDefault();
        distance = Math.min(dy, 88);
        setPullDistance(distance);
      } else {
        distance = 0;
        setPullDistance(0);
      }
    };
    const touchEnd = () => {
      const pulled = start !== null && distance >= 72;
      reset();
      if (pulled) requestAllBankSync().catch((e) => toastRef.current.error(errorMessage(e)));
    };
    main.addEventListener("touchstart", touchStart, { passive: true });
    main.addEventListener("touchmove", touchMove, { passive: false });
    main.addEventListener("touchend", touchEnd, { passive: true });
    main.addEventListener("touchcancel", reset, { passive: true });
    return () => {
      main.removeEventListener("touchstart", touchStart);
      main.removeEventListener("touchmove", touchMove);
      main.removeEventListener("touchend", touchEnd);
      main.removeEventListener("touchcancel", reset);
    };
  }, [canSync, route]);

  useEffect(() => {
    if ((!warm || !lockKnown) && !loadError) return;
    let live = true;
    dismissSplash().then(() => {
      setSplashGone(true);
      if (live && warm) laterQueries().reduce((chain, query) => chain.then(() => prefetch([query])), Promise.resolve());
    });
    return () => {
      live = false;
    };
  }, [warm, lockKnown, loadError]);

  useEffect(() => {
    const mq = window.matchMedia(DARK_QUERY);
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  }, []);

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.classList.add("theme-switching");
    root.classList.toggle("dark", dark);
    const id = requestAnimationFrame(() => root.classList.remove("theme-switching"));
    return () => cancelAnimationFrame(id);
  }, [dark]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      const key = e.key.toLowerCase();
      if (key === "k" && !e.shiftKey) {
        e.preventDefault();
        setPaletteOpen((o) => !o);
      } else if (key === "h" && e.shiftKey) {
        e.preventDefault();
        setMasked(!isMasked());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setMasked]);

  const setTheme = useCallback((next: Theme) => {
    try {
      localStorage.setItem("theme", next);
    } catch {
      return;
    }
    setThemeState(next);
  }, []);

  const show = useCallback((next: Route, nextParams: RouteParams) => {
    setRoute(next);
    setParams(nextParams);
    setVisit((v) => v + 1);
    if (mainRef.current) mainRef.current.scrollTop = 0;
  }, []);

  const go = useCallback(
    (next: Route, nextParams: RouteParams = {}) => {
      navigateTo(next, lasting(nextParams));
      show(next, nextParams);
    },
    [show],
  );

  useEffect(() => startHistory((next, nextParams) => show(next, lasting(nextParams))), [show]);

  if (loadError) {
    return (
      <div className="mx-auto max-w-md p-6 pt-14">
        <div className="fixed inset-x-0 top-0 h-12" data-tauri-drag-region />
        <ErrorNote message={loadError} />
      </div>
    );
  }
  if (!settings || !warm || locked === null) return null;
  if (locked) return <LockScreen ready={splashGone} onUnlock={() => setLocked(false)} />;

  const page = (() => {
    switch (route) {
      case "overview":
        return <Overview />;
      case "statistics":
        return <Statistics />;
      case "transactions":
        return <Transactions />;
      case "contracts":
        return <Contracts />;
      case "wealth":
        return <Wealth />;
      case "settings":
        return <SettingsPage />;
    }
  })();

  return (
    <AppContext.Provider value={{ route, params, go, settings, reloadSettings, theme, setTheme, openSearch: () => setPaletteOpen(true) }}>
      <div className="relative isolate flex h-full flex-col">
        <div className="sky" aria-hidden />
        <header
          className={cx(
            "grid h-12 shrink-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-2 pr-2 md:grid-cols-[1fr_minmax(0,28rem)_1fr] md:gap-4 md:pl-0 touch:h-16 max-md:touch:pr-3",
            IS_MAC ? "pl-24" : "pl-2 max-md:touch:pl-4",
          )}
          data-tauri-drag-region="deep"
        >
          <button
            type="button"
            onClick={() => setPaletteOpen(true)}
            className="glass flex h-8 w-full min-w-0 items-center gap-2 rounded-md border px-2.5 text-body text-fg/70 transition-colors duration-150 hover:text-fg md:col-start-2 touch:h-11 touch:gap-2.5 touch:rounded-lg touch:px-3.5"
          >
            <Search className="size-3.5 shrink-0 touch:size-4" />
            <span className="truncate max-md:hidden">{t("Search or run an action…")}</span>
            <span className="truncate md:hidden">{t("Search")}</span>
            <kbd className="ml-auto hidden rounded border border-fg/15 px-1 text-2xs md:inline touch:hidden">{keys("⌘K", "Ctrl+K")}</kbd>
          </button>
          <div className="flex items-center justify-end gap-1 md:pr-2">
            <button
              type="button"
              onClick={() => setAdding(true)}
              aria-label={t("Add")}
              className="inline-flex size-8 shrink-0 items-center justify-center rounded-md text-fg/70 hover:bg-hover hover:text-fg md:hidden touch:size-11 touch:rounded-lg"
            >
              <Plus className="size-4 touch:size-5" />
            </button>
            <PrivacyToggle />
          </div>
        </header>
        <div className="flex min-h-0 flex-1">
          <aside data-sync-rail className="rail mb-2 ml-2 hidden w-[224px] shrink-0 flex-col overflow-hidden rounded-[10px] border md:flex">
            <nav className="flex flex-1 flex-col gap-0.5 px-2 pt-2" aria-label={t("Main navigation")}>
              {RAIL.map((n) => (
                <NavButton key={n.route} active={route === n.route} onClick={() => go(n.route)} icon={<n.icon className="size-4" />} label={n.label} />
              ))}
            </nav>
            <UpdateHint update={update} onOpen={() => go("settings")} className="mx-2 mb-2" />
            <div className="border-t border-line p-2">
              <NavButton active={route === "settings"} onClick={() => go("settings")} icon={<SettingsIcon className="size-4" />} label={t("Settings")} />
            </div>
          </aside>

          <main
            ref={mainRef}
            onScroll={(e) => e.currentTarget.toggleAttribute("data-scrolled", e.currentTarget.scrollTop > 0)}
            className="content relative min-h-0 min-w-0 flex-1 overflow-y-scroll"
          >
            {pullDistance > 0 && (
              <div
                role="status"
                aria-live="polite"
                className="pointer-events-none absolute inset-x-0 top-2 z-10 flex justify-center text-xs text-muted md:hidden"
                style={{ transform: `translateY(${Math.min(pullDistance / 2, 36)}px)` }}
              >
                {pullDistance >= 72 ? t("Release to sync accounts") : t("Pull to sync accounts")}
              </div>
            )}
            <div key={visit} className="anim-page mx-auto w-full max-w-[1240px] px-4 pt-2 pb-28 md:px-6 md:py-6">
              {page}
            </div>
          </main>
        </div>

        <nav
          aria-label={t("Main navigation")}
          className="tabbar glass fixed inset-x-0 bottom-0 z-30 grid grid-cols-5 border-t px-1 pb-[env(safe-area-inset-bottom)] md:hidden"
        >
          {NAV.map((n) => {
            const active = tabFor(route) === n.route;
            return (
              <button
                key={n.route}
                type="button"
                onClick={() => (route === n.route ? mainRef.current?.scrollTo({ top: 0, behavior: "smooth" }) : go(n.route))}
                aria-current={active ? "page" : undefined}
                className={cx("group flex min-w-0 flex-col items-center gap-1 pt-2 pb-2 text-[11px] tracking-[-0.01em]", active ? "font-medium text-fg" : "text-fg/60")}
              >
                <span
                  className={cx(
                    "relative flex h-8 w-14 items-center justify-center rounded-full border transition-[background-color,border-color] duration-200 group-active:scale-95",
                    active ? "nav-active" : "border-transparent",
                  )}
                >
                  <n.icon className="size-5" strokeWidth={active ? 2 : 1.75} />
                  {n.route === "settings" && update.hinted && (
                    <span className="absolute top-1 right-3.5 size-2 rounded-full bg-info">
                      <span className="sr-only">{t("Update available")}</span>
                    </span>
                  )}
                </span>
                <span className="max-w-full truncate px-0.5">{n.label}</span>
              </button>
            );
          })}
        </nav>
      </div>
      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      <SyncConflict onDownloaded={reloadSettings} />
      <BankSyncHost />
      <SyncStatusDock />
      <Sheet open={adding} onClose={() => setAdding(false)} title={t("Add")}>
        <div className="flex flex-col gap-1">
          {ADD.map((a) => (
            <button
              key={a.label}
              type="button"
              onClick={() => {
                setAdding(false);
                afterBack(() => go("transactions", a.params));
              }}
              className="flex h-12 items-center gap-3 rounded-lg px-3 text-left text-body active:bg-hover"
            >
              <a.icon className="size-5 text-fg/70" />
              {a.label}
            </button>
          ))}
        </div>
      </Sheet>
    </AppContext.Provider>
  );
}
