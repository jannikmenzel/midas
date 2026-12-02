import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ArrowDown, ArrowLeftRight, ArrowUp, ChevronDown, LineChart, Plus, RefreshCw, Upload } from "lucide-react";
import { api, errorMessage, type Holding, type Point, type Range, type Security, type Trade } from "../lib/api";
import { date, money, relativeTime } from "../lib/format";
import { useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { t } from "../lib/i18n";
import { SECURITY_KINDS, TRADE_KINDS } from "../lib/labels";
import { dataChanged, useApp, useDataChanged } from "../lib/nav";
import { percent, price, quantity } from "../lib/units";
import { BENCHMARK_COLOR, NetWorthChart, ReturnChart, type Series } from "../components/NetWorthChart";
import { AccountSheet, type AccountTarget } from "../components/AccountSheet";
import { SecuritySheet, TradeSheet, type SecurityTarget, type TradeTarget } from "../components/DepotSheets";
import { ImportDialog } from "../components/ImportDialog";
import { EmergencyFund } from "../components/EmergencyFund";
import { Amount, AnimatedMoney, Button, Card, cx, Empty, PageHeader, PickSelect, Segmented, Skeleton, Tabs, useToast } from "../components/ui";

const RANGES: { value: Range; label: string }[] = [
  { value: "1m", label: t("1M") },
  { value: "3m", label: t("3M") },
  { value: "6m", label: t("6M") },
  { value: "ytd", label: t("YTD") },
  { value: "1y", label: t("1Y") },
  { value: "5y", label: t("5Y") },
  { value: "max", label: t("Max") },
];

type Tab = "positions" | "orders";

const SERIES: Series[] = ["total", "depot", "brokerage"];
const SERIES_LABELS: Record<Series, string> = { total: t("Net worth"), depot: t("Depot"), brokerage: t("Brokerage") };
const BENCHMARKS = [
  { value: "msci_world", label: "MSCI World", description: t("ETF in euros, dividends reinvested") },
  { value: "msci_acwi", label: "MSCI ACWI", description: t("ETF in euros, dividends reinvested") },
  { value: "msci_acwi_imi", label: "MSCI ACWI IMI", description: t("ETF in euros, dividends reinvested") },
  { value: "sp500", label: "S&P 500", description: t("ETF in euros, dividends reinvested") },
  { value: "inflation", label: t("Inflation"), description: t("Consumer prices in Germany, Eurostat") },
];

export function visibleHistory(points: Point[], series: Series): Point[] {
  if (series !== "depot") return points;
  const first = points.findIndex((p) => p.securities_cents !== 0 || p.invested_cents !== 0);
  return first < 0 ? points : points.slice(first);
}

function Change({ cents, pct, className }: { cents: number; pct: number | null; className?: string }) {
  return (
    <span className={cx("tabular", cents > 0 ? "text-pos" : cents < 0 ? "text-neg" : "text-muted", className)}>
      {money(cents, "EUR", { sign: true })} {pct !== null && <span>({percent(pct)})</span>}
    </span>
  );
}

const SHADES = [100, 52, 27, 14, 8];

function shade(i: number): string {
  return `color-mix(in srgb, var(--fg) ${SHADES[Math.min(i, SHADES.length - 1)]}%, transparent)`;
}

function StackBar({ parts }: { parts: { key: string; label: string; value: number }[] }) {
  const positive = parts.filter((p) => p.value > 0).sort((a, b) => b.value - a.value);
  const negative = parts.filter((p) => p.value < 0);
  const total = positive.reduce((s, p) => s + p.value, 0);
  if (total <= 0) return null;
  const rows = [
    ...positive.map((p, i) => ({ ...p, color: shade(i), share: Math.round((p.value / total) * 100) })),
    ...negative.map((p) => ({ ...p, color: "var(--neg)", share: null })),
  ];
  return (
    <div className="flex flex-col gap-5">
      <div className="flex h-2 gap-[3px]" aria-hidden>
        {positive.map((p, i) => (
          <span key={p.key} className="min-w-1 rounded-full" style={{ flexGrow: p.value, flexBasis: 0, background: shade(i) }} />
        ))}
      </div>
      <dl className="grid grid-cols-[repeat(auto-fit,minmax(5rem,1fr))] gap-x-4 gap-y-4 sm:grid-cols-[repeat(auto-fit,minmax(9rem,1fr))] sm:gap-x-6">
        {rows.map((p) => (
          <div key={p.key} className="min-w-0">
            <dt className="flex items-center gap-1.5 text-xs text-muted">
              <span className="size-2 shrink-0 rounded-[3px]" style={{ background: p.color }} />
              <span className="truncate">{p.label}</span>
            </dt>
            <dd className="tabular mt-1 text-xl leading-7 font-semibold tracking-tight">{p.share === null ? money(p.value) : `${p.share} %`}</dd>
            {p.share !== null && <dd className="tabular text-xs text-muted">{money(p.value)}</dd>}
          </div>
        ))}
      </dl>
    </div>
  );
}

const HOLDING_COLS = "grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 px-3 md:grid-cols-[minmax(0,1fr)_7.5rem_7.5rem_4.5rem_10.5rem] md:px-4";

function HoldingHeader() {
  return (
    <div className={cx(HOLDING_COLS, "border-b border-line py-2 text-xs text-muted max-md:hidden")}>
      <span>{t("Security")}</span>
      <span className="text-right">{t("Avg. price")}</span>
      <span className="text-right">{t("Price")}</span>
      <span className="text-right">{t("Weight")}</span>
      <span className="text-right">{t("Value")}</span>
    </div>
  );
}

function HoldingRow({ h, onOpen }: { h: Holding; onOpen: () => void }) {
  return (
    <li>
      <button type="button" onClick={onOpen} className={cx(HOLDING_COLS, "w-full items-baseline py-2.5 text-left hover:bg-subtle")}>
        <span className="min-w-0">
          <span className="block truncate text-body font-medium">{h.name}</span>
          <span className="flex gap-2 truncate text-xs text-muted">
            <span>{SECURITY_KINDS[h.kind]}</span>
            <span className="tabular">
              {quantity(h.quantity)} {t("units")}
            </span>
          </span>
        </span>
        <span className="tabular hidden text-right text-body md:block">{price(h.avg_price_micros, h.currency)}</span>
        <span className="hidden text-right md:block">
          <span className="tabular block text-body">{price(h.price_micros, h.currency)}</span>
          <span className="tabular block text-xs text-muted">{h.price_date ? date(h.price_date) : t("Last order")}</span>
        </span>
        <span className="tabular hidden text-right text-body md:block">{percent(h.weight_pct, false)}</span>
        <span className="flex flex-col items-end">
          <span className="tabular text-body font-medium">{money(h.value_cents, h.currency)}</span>
          <Change cents={h.unrealized_cents} pct={h.unrealized_pct} className="text-xs whitespace-nowrap" />
        </span>
      </button>
    </li>
  );
}

function Positions({ onSecurity, onTrade, onImport }: { onSecurity: (s: Security) => void; onTrade: (t: TradeTarget) => void; onImport: () => void }) {
  const toast = useToast();
  const { settings, reloadSettings } = useApp();
  const portfolio = useQuery(queries.portfolio());
  const securities = useQuery(queries.securities());
  const [showClosed, setShowClosed] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  useDataChanged(() => {
    portfolio.reload();
    securities.reload();
  });

  const p = portfolio.data;
  const open = (h: Holding) => {
    const s = securities.data?.find((x) => x.id === h.security_id);
    if (s) onSecurity(s);
  };
  const refresh = async () => {
    setRefreshing(true);
    try {
      const r = await api.refreshQuotes();
      if (r.failed.length) toast.warn(t("Prices updated, not found: {names}", { names: r.failed.join(", ") }));
      else toast.success(t("Prices updated for {n} securities", { n: r.updated }));
      dataChanged();
      reloadSettings();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setRefreshing(false);
    }
  };

  if (!p)
    return (
      <Card title={t("Positions")}>
        <Skeleton rows={4} />
      </Card>
    );
  const total = p.unrealized_cents + p.realized_cents + p.dividends_cents;
  const pricesFrom = settings.quotes_refreshed_at ? t("Prices from {when}", { when: relativeTime(settings.quotes_refreshed_at) }) : undefined;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex gap-2 md:hidden">
        {settings.quotes_enabled && (
          <Button icon={<RefreshCw className={cx("size-4", refreshing && "animate-spin")} />} onClick={refresh} disabled={refreshing} title={pricesFrom} className="flex-1">
            {t("Update prices")}
          </Button>
        )}
        <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => onTrade({ new: true })} className="flex-1">
          {t("Order")}
        </Button>
      </div>
      <Card
        title={t("Positions")}
        meta={(p.open.length > 0 || p.closed.length > 0) && <Change cents={total} pct={p.cost_cents > 0 ? (total / p.cost_cents) * 100 : null} className="truncate text-xs" />}
        actions={
          <div className="flex items-center gap-2 max-md:hidden">
            {settings.quotes_enabled && (
              <Button size="sm" icon={<RefreshCw className={cx("size-3.5", refreshing && "animate-spin")} />} onClick={refresh} disabled={refreshing} title={pricesFrom}>
                {t("Update prices")}
              </Button>
            )}
            <Button size="sm" icon={<Upload className="size-3.5" />} onClick={onImport}>
              {t("Import")}
            </Button>
            <Button size="sm" variant="primary" icon={<Plus className="size-3.5" />} onClick={() => onTrade({ new: true })}>
              {t("Order")}
            </Button>
          </div>
        }
      >
        {p.open.length === 0 ? (
          <Empty icon={<LineChart className="size-6" />} title={t("No positions yet")} text={t("Record a buy order to start tracking your depot.")} />
        ) : (
          <>
            {p.by_kind.length > 1 && (
              <div className="border-b border-line p-4">
                <StackBar parts={p.by_kind.map((k) => ({ key: k.key, label: SECURITY_KINDS[k.key], value: k.value_cents }))} />
              </div>
            )}
            <HoldingHeader />
            <ul className="divide-y divide-line">
              {p.open.map((h) => (
                <HoldingRow key={`${h.account_id}-${h.security_id}`} h={h} onOpen={() => open(h)} />
              ))}
            </ul>
          </>
        )}
        {p.closed.length > 0 && (
          <div className="border-t border-line">
            <button type="button" onClick={() => setShowClosed(!showClosed)} className="flex w-full items-center gap-2 px-4 py-2 text-xs text-muted hover:text-fg">
              <ChevronDown className={cx("size-3.5 transition-transform", showClosed && "rotate-180")} />
              {t("Closed positions ({n})", { n: p.closed.length })}
            </button>
            {showClosed && (
              <ul className="divide-y divide-line">
                {p.closed.map((h) => (
                  <li key={`${h.account_id}-${h.security_id}`}>
                    <button type="button" onClick={() => open(h)} className="group flex w-full items-center gap-3 px-4 py-2 text-left text-body hover:bg-subtle">
                      <span className="min-w-0 flex-1 truncate">{h.name}</span>
                      <Change cents={h.realized_cents + h.dividends_cents} pct={null} className="text-right" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </Card>
    </div>
  );
}

function RangeBar({ range, onRange, extra }: { range: Range; onRange: (r: Range) => void; extra?: ReactNode }) {
  return (
    <div className="flex items-center justify-center gap-3 overflow-x-auto border-t border-line px-2 py-2 @min-[40rem]:justify-between @min-[40rem]:px-3">
      <div className="flex gap-1">
        {RANGES.map((r) => (
          <button
            key={r.value}
            type="button"
            onClick={() => onRange(r.value)}
            className={cx("rounded-md px-2.5 py-1 text-xs touch:px-3 touch:py-2", range === r.value ? "raised bg-panel font-medium text-fg" : "text-muted hover:text-fg")}
          >
            {r.label}
          </button>
        ))}
      </div>
      {extra && <div className="hidden shrink-0 @min-[40rem]:block">{extra}</div>}
    </div>
  );
}

function Brokerage({ range, onRange, switcher }: { range: Range; onRange: (r: Range) => void; switcher: ReactNode }) {
  const toast = useToast();
  const perf = useQuery(queries.performance(range));
  useDataChanged(perf.reload);
  const p = perf.data;
  const selected = p?.benchmark?.key ?? "";
  const label = BENCHMARKS.find((b) => b.value === selected)?.label;
  useEffect(() => {
    if (!selected) return;
    api
      .refreshBenchmark(false)
      .then((updated) => {
        if (updated) perf.reload();
      })
      .catch(() => {});
  }, [selected]);
  const bench = p?.benchmark?.return_pct ?? null;
  const versus = p && bench !== null && (
    <>
      <span className="mr-1.5 inline-block h-0.5 w-3 rounded-full align-middle" style={{ background: BENCHMARK_COLOR }} aria-hidden />
      {bench < p.return_pct && <ArrowDown className="mr-0.5 inline size-3.5 align-[-2px] text-neg" aria-label={t("Worse than your depot")} />}
      {bench > p.return_pct && <ArrowUp className="mr-0.5 inline size-3.5 align-[-2px] text-pos" aria-label={t("Better than your depot")} />}
      <span className="tabular">{percent(bench)}</span>
    </>
  );
  const picker = (className: string) => (
    <PickSelect
      value={selected}
      options={[{ value: "", label: t("No comparison") }, ...BENCHMARKS]}
      onChange={choose}
      placeholder={t("Compare with")}
      aria-label={t("Compare with")}
      className={className}
    />
  );
  const choose = async (key: string) => {
    try {
      await api.setBenchmark(key || null);
      if (key) await api.refreshBenchmark(true);
    } catch (e) {
      toast.warn(errorMessage(e));
    }
    perf.reload();
  };
  return (
    <>
      <div className="flex items-start justify-between gap-3 px-4 pt-4 md:flex-wrap">
        <div className="min-w-0">
          <span className="text-xs text-muted">{t("Performance")}</span>
          <div className="mt-0.5 h-8 leading-8 whitespace-nowrap">
            <span className="tabular text-2xl font-semibold tracking-tight">
              {p ? percent(p.return_pct) : <span className="inline-block h-6 w-[7ch] animate-pulse rounded bg-subtle align-middle" />}
            </span>
            {p && bench !== null && (
              <span className="ml-4 hidden text-body @min-[40rem]:inline">
                {versus}
                <span className="ml-1.5 text-muted">{label}</span>
              </span>
            )}
          </div>
        </div>
        {switcher}
      </div>
      <div className="mt-1.5 flex h-6 items-center justify-between gap-3 px-4 text-body">
        <span className="shrink-0">{p && p.points.length > 1 && <Change cents={p.gain_cents} pct={null} />}</span>
        <span className="flex min-w-0 items-center justify-end gap-2 @min-[40rem]:hidden">
          {p && bench !== null && <span className="shrink-0 whitespace-nowrap">{versus}</span>}
          {picker("h-6 w-40 min-w-0 text-xs")}
        </span>
      </div>
      <div className="px-2 pt-4">
        {perf.loading && !p ? (
          <Skeleton height={220} />
        ) : p && p.points.length > 0 ? (
          <ReturnChart points={p.points} benchmark={label} />
        ) : (
          <div className="flex h-[220px] items-center justify-center text-body text-muted">{t("No orders yet")}</div>
        )}
      </div>
      <RangeBar
        range={range}
        onRange={onRange}
        extra={
          <span className="flex items-center gap-2 text-xs text-muted">
            {t("Compare with")}
            {picker("h-6 w-44 text-xs")}
          </span>
        }
      />
    </>
  );
}

function Orders({ onOpen }: { onOpen: (t: Trade) => void }) {
  const trades = useQuery(queries.trades());
  useDataChanged(trades.reload);
  const items = trades.data ?? [];
  return (
    <Card>
      {items.length === 0 ? (
        <Empty title={t("No orders yet")} />
      ) : (
        <ul className="divide-y divide-line">
          {items.map((tr) => {
            const cents = tr.kind === "dividend" ? tr.amount_cents - tr.taxes_cents - tr.fees_cents : Math.round((tr.quantity * tr.price_micros) / 1e12);
            return (
              <li key={tr.id}>
                <button type="button" onClick={() => onOpen(tr)} className="group flex w-full items-center gap-3 px-3 py-2.5 text-left hover:bg-subtle md:px-4">
                  <span className="w-20 shrink-0 text-xs text-muted">{date(tr.date)}</span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-body font-medium">{tr.security_name}</span>
                    <span className="block truncate text-xs text-muted">
                      {TRADE_KINDS[tr.kind]}
                      {(tr.kind === "buy" || tr.kind === "sell") && ` · ${quantity(tr.quantity)} × ${price(tr.price_micros)}`}
                      {tr.kind === "split" && ` · ${quantity(tr.quantity)} : 1`}
                    </span>
                  </span>
                  {tr.kind !== "split" && <Amount cents={tr.kind === "buy" ? -cents : cents} className="text-right text-body" />}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}

export default function Wealth() {
  const [range, setRange] = useState<Range>("1y");
  const [series, setSeries] = useState<Series>("total");
  const [tab, setTab] = useState<Tab>("positions");
  const [accountSheet, setAccountSheet] = useState<AccountTarget>(null);
  const [securitySheet, setSecuritySheet] = useState<SecurityTarget>(null);
  const [tradeSheet, setTradeSheet] = useState<TradeTarget>(null);
  const [importing, setImporting] = useState(false);
  const worth = useQuery(queries.netWorth());
  const history = useQuery(queries.history(range));
  const accounts = useQuery(queries.accounts());
  const securities = useQuery(queries.securities());

  useDataChanged(() => {
    worth.reload();
    history.reload();
    accounts.reload();
    securities.reload();
  });

  const panels = useRef<HTMLDivElement>(null);
  const [panelHeight, setPanelHeight] = useState(0);
  useLayoutEffect(() => {
    const el = panels.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(([entry]) => setPanelHeight((h) => Math.max(h, Math.ceil(entry.contentRect.height))));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useLayoutEffect(() => setPanelHeight(0), [tab]);

  const w = worth.data;
  const points = visibleHistory(history.data ?? [], series);
  const pick = (i: number) => (series === "total" ? points[i]?.total_cents : points[i]?.securities_cents) ?? 0;
  const first = points.length ? pick(0) : 0;
  const last = points.length ? pick(points.length - 1) : 0;
  const delta = last - first;
  const pct = first !== 0 ? (delta / Math.abs(first)) * 100 : null;
  const accountList = accounts.data ?? [];
  const hasDepot = accountList.some((a) => a.kind === "depot" || a.kind === "crypto");
  const next = SERIES[(SERIES.indexOf(series) + 1) % SERIES.length];
  const switcher = hasDepot && (
    <>
      <div className="max-md:hidden">
        <Segmented items={SERIES.map((value) => ({ value, label: SERIES_LABELS[value] }))} value={series} onChange={setSeries} />
      </div>
      <button
        type="button"
        onClick={() => setSeries(next)}
        aria-label={SERIES_LABELS[next]}
        title={SERIES_LABELS[next]}
        className="raised -mt-1 -mr-1 inline-flex size-10 shrink-0 items-center justify-center rounded-lg border border-line bg-panel text-fg/80 transition-transform duration-100 active:scale-95 md:hidden"
      >
        <ArrowLeftRight className="size-4" />
      </button>
    </>
  );

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title={t("Wealth")}
        subtitle={t("Net worth, depot and everything you own or owe.")}
        primary={{
          label: t("Add account"),
          icon: <Plus className="size-3.5" />,
          onClick: () => setAccountSheet({ kind: "depot" }),
        }}
      />

      <Card className="@container overflow-hidden">
        {series === "brokerage" ? (
          <Brokerage range={range} onRange={setRange} switcher={switcher} />
        ) : (
          <>
            <div className="flex items-start justify-between gap-3 px-4 pt-4 md:flex-wrap">
              <div className="min-w-0">
                <span className="text-xs text-muted">{series === "total" ? t("Net worth") : t("Depot value")}</span>
                <div className="tabular mt-0.5 h-8 text-2xl leading-8 font-semibold tracking-tight">
                  {w ? (
                    <AnimatedMoney cents={series === "total" ? w.total_cents : w.securities_cents} />
                  ) : (
                    <span className="inline-block h-6 w-[7ch] animate-pulse rounded bg-subtle align-middle" />
                  )}
                </div>
              </div>
              {switcher}
            </div>
            <div className="mt-1.5 flex h-6 items-center px-4 text-body">{points.length > 1 && <Change cents={delta} pct={pct} />}</div>
            <div className="px-2 pt-4">{history.loading && !history.data ? <Skeleton height={220} /> : <NetWorthChart points={points} series={series} />}</div>
            <RangeBar range={range} onRange={setRange} />
          </>
        )}
      </Card>

      <EmergencyFund />

      <Tabs
        items={[
          { value: "positions", label: t("Positions") },
          { value: "orders", label: t("Orders") },
        ]}
        value={tab}
        onChange={setTab}
      />

      <div style={{ minHeight: panelHeight }}>
        <div ref={panels}>
          <div hidden={tab !== "positions"}>
            {hasDepot ? (
              <Positions onSecurity={(s) => setSecuritySheet(s)} onTrade={setTradeSheet} onImport={() => setImporting(true)} />
            ) : (
              <Card>
                <Empty
                  icon={<LineChart className="size-6" />}
                  title={t("No depot yet")}
                  text={t("Add a brokerage account to track stocks, ETFs and crypto.")}
                  action={
                    <Button variant="primary" icon={<Plus className="size-3.5" />} onClick={() => setAccountSheet({ kind: "depot" })}>
                      {t("Add depot")}
                    </Button>
                  }
                />
              </Card>
            )}
          </div>
          <div hidden={tab !== "orders"}>
            <Orders onOpen={(tr) => setTradeSheet(tr)} />
          </div>
        </div>
      </div>

      <AccountSheet target={accountSheet} onClose={() => setAccountSheet(null)} />
      <ImportDialog open={importing} onClose={() => setImporting(false)} accounts={accountList} mode="trades" />
      <SecuritySheet
        target={securitySheet}
        onClose={() => setSecuritySheet(null)}
        onSaved={(id) => setTradeSheet((current) => (current && "new" in current ? { ...current, security_id: id } : current))}
      />
      <TradeSheet
        target={tradeSheet}
        securities={securities.data ?? []}
        accounts={accountList}
        onClose={() => setTradeSheet(null)}
        onNewSecurity={() => setSecuritySheet({ new: true })}
      />
    </div>
  );
}
