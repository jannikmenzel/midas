import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ArrowLeftRight, ChartColumn, Eye, EyeOff, Landmark, LayoutDashboard, Plus, Repeat, Search, Settings as SettingsIcon, Upload, Wallet } from "lucide-react";
import { api, type Account, type Contract, type Transaction } from "../lib/api";
import { date, money } from "../lib/format";
import { useDebounced } from "../lib/hooks";
import { useApp, type Route, type RouteParams } from "../lib/nav";
import { cx, usePresence } from "./ui";
import { useBackClose } from "./overlay";
import { t } from "../lib/i18n";
import { isTouch, keys, useCompact } from "../lib/platform";
import { openImport } from "./ImportDialog";
import { usePrivacy } from "../lib/privacy";

interface Item {
  id: string;
  group: string;
  title: string;
  subtitle?: string | null;
  meta?: string;
  note?: string;
  icon: ReactNode;
  run: () => void;
}

const PAGES: { route: Route; label: string; icon: ReactNode }[] = [
  { route: "overview", label: t("Overview"), icon: <LayoutDashboard className="size-4" /> },
  { route: "transactions", label: t("Transactions"), icon: <ArrowLeftRight className="size-4" /> },
  { route: "contracts", label: t("Contracts"), icon: <Repeat className="size-4" /> },
  { route: "wealth", label: t("Wealth"), icon: <Landmark className="size-4" /> },
  { route: "statistics", label: t("Statistics"), icon: <ChartColumn className="size-4" /> },
  { route: "settings", label: t("Settings"), icon: <SettingsIcon className="size-4" /> },
];

const matches = (q: string, ...fields: (string | null | undefined)[]) => fields.some((f) => f?.toLowerCase().includes(q));

export function CommandPalette({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { go } = useApp();
  const compact = useCompact();
  const [masked, setMasked] = usePrivacy();
  const [query, setQuery] = useState("");
  const [transactions, setTransactions] = useState<Transaction[]>([]);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [contracts, setContracts] = useState<Contract[]>([]);
  const [active, setActive] = useState(0);
  const debounced = useDebounced(query, 180);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    setTransactions([]);
    setActive(0);
    setTimeout(() => inputRef.current?.focus(), 0);
    api.listAccounts().then(setAccounts).catch(() => setAccounts([]));
    api.listContracts().then(setContracts).catch(() => setContracts([]));
  }, [open]);

  useEffect(() => {
    if (!open || debounced.trim().length < 2) {
      setTransactions([]);
      return;
    }
    api
      .listTransactions({ search: debounced.trim(), limit: 8 })
      .then((page) => setTransactions(page.items))
      .catch(() => setTransactions([]));
  }, [debounced, open]);

  const navigate = (route: Route, params?: RouteParams) => {
    go(route, params);
    onClose();
  };

  const items: Item[] = useMemo(() => {
    const q = query.trim().toLowerCase();
    const actions: Item[] = [
      { id: "a-transaction", group: t("Actions"), title: t("New transaction"), icon: <Plus className="size-4" />, run: () => navigate("transactions", { new: "1" }) },
      { id: "a-import", group: t("Actions"), title: t("Import"), icon: <Upload className="size-4" />, run: () => {
          onClose();
          openImport();
        } },
      { id: "a-contract", group: t("Actions"), title: t("New contract"), icon: <Plus className="size-4" />, run: () => navigate("contracts", { new: "1" }) },
      {
        id: "a-mask",
        group: t("Actions"),
        title: masked ? t("Show amounts") : t("Hide amounts"),
        meta: isTouch() ? undefined : keys("⇧⌘H", "Ctrl+Shift+H"),
        icon: masked ? <Eye className="size-4" /> : <EyeOff className="size-4" />,
        run: () => {
          setMasked(!masked);
          onClose();
        },
      },
    ];
    const pages: Item[] = PAGES.map((p) => ({ id: `p-${p.route}`, group: t("Pages"), title: p.label, icon: p.icon, run: () => navigate(p.route) }));
    const found: Item[] =
      q.length < 2
        ? []
        : [
            ...transactions.map((tx) => ({
              id: `t-${tx.id}`,
              group: t("Transactions"),
              title: tx.name || tx.counterparty || tx.purpose || t("Transaction"),
              subtitle: tx.name || tx.counterparty ? tx.purpose : null,
              meta: money(tx.amount_cents, tx.currency),
              note: date(tx.date),
              icon: <ArrowLeftRight className="size-4" />,
              run: () => navigate("transactions", compact ? { open: tx.id } : { search: query.trim(), open: tx.id }),
            })),
            ...accounts
              .filter((a) => !a.archived && matches(q, a.name, a.institution))
              .map((a) => ({
                id: `a-${a.id}`,
                group: t("Accounts"),
                title: a.name,
                subtitle: a.institution,
                meta: money(a.balance_cents, a.currency),
                icon: <Wallet className="size-4" />,
                run: () => navigate("transactions", { account: a.id }),
              })),
            ...contracts
              .filter((c) => matches(q, c.name, c.match_counterparty))
              .map((c) => ({
                id: `c-${c.id}`,
                group: t("Contracts"),
                title: c.name,
                subtitle: c.match_counterparty,
                meta: money(c.amount_cents, c.currency),
                icon: <Repeat className="size-4" />,
                run: () => navigate("contracts", { open: c.id }),
              })),
          ];
    const keep = (list: Item[]) => (q ? list.filter((i) => i.title.toLowerCase().includes(q)) : list);
    return [...found, ...keep(actions), ...keep(pages)];
  }, [transactions, accounts, contracts, query, masked, compact]);

  useEffect(() => setActive(0), [items.length]);

  const { visible, state } = usePresence(open);
  useBackClose(open, onClose);
  if (!visible) return null;

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(a + 1, items.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    } else if (e.key === "Enter") {
      items[active]?.run();
    } else if (e.key === "Escape") {
      onClose();
    }
  };

  let lastGroup = "";
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center px-4 pt-[12vh] max-md:p-0" data-state={state}>
      <div className="anim-overlay absolute inset-0 bg-overlay" onClick={onClose} />
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("Search")}
        className="floating anim-dialog relative w-full max-w-xl overflow-hidden rounded-xl border border-line bg-panel max-md:flex max-md:h-full max-md:max-w-none max-md:flex-col max-md:rounded-none max-md:border-0 max-md:pt-[env(safe-area-inset-top)] max-md:pb-[var(--kb,0px)]"
      >
        <div className="flex items-center gap-2 border-b border-line px-4 max-md:gap-3 max-md:pr-2">
          <Search className="size-4 shrink-0 text-muted" />
          <input
            ref={inputRef}
            enterKeyHint="go"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={onKey}
            placeholder={t("Transactions, accounts, contracts…")}
            className="h-12 min-w-0 flex-1 bg-transparent text-[14px] outline-none placeholder:text-muted max-md:h-14 touch:text-base [&::-webkit-search-cancel-button]:hidden"
          />
          <button type="button" onClick={onClose} className="shrink-0 rounded-md px-2 py-2 text-body font-medium text-fg/70 active:bg-hover md:hidden">
            {t("Cancel")}
          </button>
        </div>
        <ul className="max-h-[52vh] overflow-y-auto overscroll-contain py-1 max-md:max-h-none max-md:flex-1 max-md:pb-[env(safe-area-inset-bottom)]" role="listbox">
          {items.length === 0 && <li className="px-4 py-6 text-center text-body text-muted">{t("No results")}</li>}
          {items.map((it, i) => {
            const header = it.group !== lastGroup ? it.group : null;
            lastGroup = it.group;
            return (
              <li key={it.id}>
                {header && <div className="px-4 pt-2 pb-1 text-2xs font-medium tracking-wide text-muted uppercase touch:pt-4">{header}</div>}
                <button
                  type="button"
                  role="option"
                  aria-selected={i === active}
                  onMouseEnter={() => setActive(i)}
                  onClick={it.run}
                  className={cx("flex w-full items-center gap-3 px-4 py-2.5 text-left touch:min-h-14 touch:gap-4 touch:active:bg-subtle", i === active && "bg-subtle touch:bg-transparent")}
                >
                  <span className="text-muted">{it.icon}</span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-body">{it.title}</span>
                    {it.subtitle && <span className="block truncate text-xs text-muted">{it.subtitle}</span>}
                  </span>
                  {it.meta && (
                    <span className="flex shrink-0 flex-col items-end text-xs text-muted tabular-nums">
                      <span>{it.meta}</span>
                      {it.note && <span>{it.note}</span>}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
