import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { ArrowLeftRight, CheckCheck, Clock, Diff, Link2, ListChecks, Plus, RotateCcw, Shapes, Upload, Wallet, X } from "lucide-react";
import { api, canResetTransaction, errorMessage, type Contract, type Transaction, type TransactionFilter, type TransactionKind, type TransactionPage } from "../lib/api";
import { date, money, PERIODS, periodRange, type PeriodKey } from "../lib/format";
import { useAsync, useDebounced, useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { locale, t } from "../lib/i18n";
import { categoryOptions, translated } from "../lib/labels";
import { dataChanged, useApp, useDataChanged } from "../lib/nav";
import { useCompact } from "../lib/platform";
import { useBackClose, useEscape } from "../components/overlay";
import { TransactionSheet, type TransactionTarget } from "../components/TransactionSheet";
import { ImportDialog } from "../components/ImportDialog";
import { clearNewBookings, newBookings } from "../components/BankSync";
import { DeleteButton } from "../components/DeleteButton";
import { DateScrubber, monthsBetween } from "../components/DateScrubber";
import { parseDateQuery } from "../lib/datequery";
import { ReviewDeck } from "../components/ReviewDeck";
import {
  Amount,
  Badge,
  Button,
  Card,
  CategoryBadge,
  CategoryDot,
  Checkbox,
  cx,
  Empty,
  ErrorNote,
  IconButton,
  Input,
  MultiSelect,
  PageHeader,
  PickSelect,
  Select,
  Skeleton,
  useToast,
} from "../components/ui";

const PAGE = 50;
const CHUNK = 1000;

export async function loadUpTo(filter: TransactionFilter): Promise<TransactionPage & { requested: number }> {
  const want = filter.limit ?? PAGE;
  const first = await api.listTransactions({ ...filter, limit: Math.min(want, CHUNK), offset: 0 });
  const items = [...first.items];
  while (items.length < want && items.length < first.total_count) {
    const next = await api.listTransactions({ ...filter, limit: Math.min(want - items.length, CHUNK), offset: items.length });
    if (next.items.length === 0) break;
    items.push(...next.items);
  }
  return { ...first, items, requested: want };
}
const NONE = "__none";

function dayLabel(iso: string): string {
  return new Date(`${iso}T12:00:00`).toLocaleDateString(locale(), { weekday: "short", day: "2-digit", month: "2-digit", year: "numeric" });
}

function useLongPress(onLongPress: () => void) {
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const fired = useRef(false);
  const cancel = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
  };
  return {
    fired,
    handlers: {
      onPointerDown: (e: React.PointerEvent) => {
        fired.current = false;
        start.current = { x: e.clientX, y: e.clientY };
        cancel();
        timer.current = setTimeout(() => {
          fired.current = true;
          onLongPress();
        }, 450);
      },
      onPointerMove: (e: React.PointerEvent) => {
        if (start.current && Math.hypot(e.clientX - start.current.x, e.clientY - start.current.y) > 8) cancel();
      },
      onPointerUp: cancel,
      onPointerCancel: cancel,
      onPointerLeave: cancel,
      onContextMenu: (e: React.MouseEvent) => e.preventDefault(),
    },
  };
}

function Row({
  tx,
  selected,
  selecting,
  compact,
  fresh,
  onToggle,
  onOpen,
}: {
  tx: Transaction;
  selected: boolean;
  selecting: boolean;
  compact: boolean;
  fresh: boolean;
  onToggle: () => void;
  onOpen: () => void;
}) {
  const transfer = Boolean(tx.transfer_peer_id);
  const title = tx.name ?? tx.counterparty ?? tx.purpose ?? (transfer ? t("Transfer") : "–");
  const tint = !transfer && tx.category_color ? tx.category_color : null;
  const press = useLongPress(onToggle);
  const picking = compact && selecting;
  return (
    <li
      style={tint ? ({ "--tint": tint } as CSSProperties) : undefined}
      {...(compact ? press.handlers : {})}
      onClick={() => {
        if (press.fired.current) return void (press.fired.current = false);
        if (picking) onToggle();
      }}
      className={cx(
        "group flex items-center gap-3 border-b border-line px-3 py-2.5 last:border-0 md:px-4 touch:py-3",
        tint
          ? cx(
              "hover:bg-[color-mix(in_srgb,var(--tint)_13%,transparent)] active:bg-[color-mix(in_srgb,var(--tint)_13%,transparent)]",
              selected ? "bg-[color-mix(in_srgb,var(--tint)_13%,transparent)]" : "bg-[color-mix(in_srgb,var(--tint)_7%,transparent)]",
            )
          : cx("hover:bg-subtle active:bg-subtle", selected && "bg-subtle"),
      )}
    >
      <span className="relative flex size-3.5 shrink-0 items-center justify-center touch:size-5">
        <span className={cx("flex items-center justify-center transition-opacity md:group-hover:opacity-0", (selected || picking) && "opacity-0")}>
          {transfer ? <ArrowLeftRight className="size-3 text-muted" /> : <CategoryDot color={tx.category_color} />}
        </span>
        <span
          className={cx(
            "absolute inset-0 items-center justify-center",
            picking ? "pointer-events-none flex" : "hidden md:flex",
            !selected && !picking && "opacity-0 group-hover:opacity-100 focus-within:opacity-100",
          )}
        >
          <Checkbox checked={selected} onChange={onToggle} label={t("Select")} />
        </span>
      </span>
      <button
        type="button"
        onClick={() => {
          if (!press.fired.current && !picking) onOpen();
        }}
        className="flex min-w-0 flex-1 touch-manipulation items-center gap-3 text-left"
      >
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            <span className="truncate text-body">{title}</span>
            {fresh && <Badge tone="pos">{t("New")}</Badge>}
            {tx.refund_peer_id && <RotateCcw className="size-3 shrink-0 text-muted" aria-label={t("Linked refund")} />}
            {tx.status === "pending" && <Clock className="size-3 shrink-0 text-warn" aria-label={t("Pending")} />}
          </span>
          <span className="mt-1 flex min-w-0 flex-wrap items-center gap-1.5 text-xs text-muted">
            {transfer ? (
              <span className="truncate">
                {tx.amount_cents < 0 ? t("To {account}", { account: tx.transfer_account_name ?? "" }) : t("From {account}", { account: tx.transfer_account_name ?? "" })}
              </span>
            ) : tx.category_name ? (
              <CategoryBadge color={tx.category_color}>{translated(tx.category_name, tx.category_builtin)}</CategoryBadge>
            ) : (
              <span className="text-warn">{t("Uncategorized")}</span>
            )}
          </span>
        </span>
        <span className="flex shrink-0 flex-col items-end gap-0.5">
          <Amount cents={tx.amount_cents} currency={tx.currency} className="text-body" />
          <span className="max-w-28 truncate text-2xs text-muted">{tx.account_name}</span>
        </span>
      </button>
    </li>
  );
}

function BulkBar({ ids, allIds, categories, contracts, resettableIds, onSelectAll, onDone }: { ids: string[]; allIds: string[]; categories: ReturnType<typeof categoryOptions>; contracts: Contract[]; resettableIds: Set<string>; onSelectAll: () => void; onDone: () => void }) {
  const toast = useToast();
  const run = async (p: Promise<number>, done: (n: number) => string) => {
    try {
      const n = await p;
      dataChanged();
      toast.success(done(n));
      return true;
    } catch (e) {
      toast.error(errorMessage(e));
      return false;
    }
  };
  const resetIds = ids.filter((id) => resettableIds.has(id));
  const reset = () => run(api.resetTransactions(resetIds), (n) => (n === 1 ? t("1 transaction reset") : t("{n} transactions reset", { n })));
  const remove = async () => {
    if (await run(api.deleteTransactions(ids), (n) => (n === 1 ? t("1 transaction deleted") : t("{n} transactions deleted", { n })))) onDone();
  };
  const setCategory = (v: string) => {
    const id = v === NONE ? null : v;
    run(api.bulkEdit({ ids, set_category: true, category_id: id }), (n) =>
      id
        ? n === 1
          ? t("Category set for 1 transaction")
          : t("Category set for {n} transactions", { n })
        : n === 1
          ? t("Category removed from 1 transaction")
          : t("Category removed from {n} transactions", { n }),
    );
  };
  const setContract = (v: string) => {
    const id = v === NONE ? null : v;
    run(api.bulkEdit({ ids, set_contract: true, contract_id: id }), (n) =>
      id
        ? n === 1
          ? t("Contract assigned to 1 transaction")
          : t("Contract assigned to {n} transactions", { n })
        : n === 1
          ? t("Contract removed from 1 transaction")
          : t("Contract removed from {n} transactions", { n }),
    );
  };
  return (
    <div className="floating anim-pop fixed inset-x-3 bottom-[calc(5.25rem+env(safe-area-inset-bottom))] z-40 mx-auto flex max-w-2xl items-center gap-1 rounded-lg md:flex-wrap md:gap-2 border border-line bg-panel px-3 py-2 md:inset-x-4 md:bottom-6 md:left-[248px] touch:rounded-2xl touch:p-3">
      <IconButton label={t("Clear selection")} onClick={onDone}>
        <X className="size-4 touch:size-5" />
      </IconButton>
      <IconButton label={t("Select all")} onClick={onSelectAll} disabled={allIds.every((id) => ids.includes(id))}>
        <CheckCheck className="size-4 touch:size-5" />
      </IconButton>
      <span className="tabular mr-auto min-w-0 truncate pl-1 text-body font-medium md:pl-0">
        <span aria-hidden className="md:hidden">
          {ids.length}
        </span>
        <span className="max-md:sr-only">{t("{n} selected", { n: ids.length })}</span>
      </span>
      <PickSelect
        value=""
        aria-label={t("Set category")}
        icon={<Shapes className="size-4" />}
        options={categories.map((o) => (o.value ? o : { ...o, value: NONE }))}
        onChange={setCategory}
      />
      <PickSelect
        value=""
        aria-label={t("Assign contract")}
        icon={<Link2 className="size-4" />}
        options={[{ value: NONE, label: t("None") }, ...contracts.map((c) => ({ value: c.id, label: c.name, description: c.match_counterparty }))]}
        onChange={setContract}
      />
      {resetIds.length > 0 && (
        <Button size="sm" collapse icon={<RotateCcw className="size-3.5" />} onClick={reset}>
          {t("Reset to import state")}
        </Button>
      )}
      <DeleteButton size="sm" collapse onConfirm={remove} />
    </div>
  );
}

export function dayGroups(items: Transaction[]) {
  const out: { day: string; items: Transaction[]; sum: number }[] = [];
  for (const tx of items) {
    const cents = tx.transfer_peer_id || tx.category_kind === "transfer" ? 0 : tx.amount_cents;
    const last = out[out.length - 1];
    if (last && last.day === tx.date) {
      last.items.push(tx);
      last.sum += cents;
    } else out.push({ day: tx.date, items: [tx], sum: cents });
  }
  return out;
}

export default function Transactions() {
  const { params } = useApp();
  const toast = useToast();
  const compact = useCompact();
  const more = useRef<HTMLDivElement>(null);
  const [search, setSearch] = useState(params.search ?? "");
  const showSearch = !compact || Boolean(search);
  const custom = params.from && params.to ? { from: params.from, to: params.to } : null;
  const [period, setPeriod] = useState<PeriodKey | "custom">(custom ? "custom" : ((params.period as PeriodKey) ?? "all"));
  const [kinds, setKinds] = useState<TransactionKind[]>(params.direction === "in" || params.direction === "out" ? [params.direction] : []);
  const [categoryIds, setCategoryIds] = useState<string[]>(params.uncategorized === "1" ? [NONE] : params.category ? [params.category] : []);
  const [accountIds, setAccountIds] = useState<string[]>(params.account ? [params.account] : []);
  const [limit, setLimit] = useState(PAGE);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [fresh] = useState(newBookings);
  useEffect(() => () => clearNewBookings(fresh), [fresh]);
  const [sheet, setSheet] = useState<TransactionTarget>(params.new === "1" ? { new: true } : null);
  const [importing, setImporting] = useState(params.import === "1");
  const debounced = useDebounced(search);

  const dateQuery = useMemo(() => parseDateQuery(debounced), [debounced]);
  const range = dateQuery ?? (period === "custom" ? custom : period === "all" ? null : periodRange(period));
  const filter: TransactionFilter = {
    search: dateQuery ? dateQuery.rest : debounced,
    account_ids: accountIds,
    category_ids: categoryIds.filter((c) => c !== NONE),
    uncategorized: categoryIds.includes(NONE),
    from: range?.from,
    to: range?.to,
    kinds: kinds.length ? kinds : ["in", "out"],
    contract_id: params.contract,
    limit,
  };
  const filterKey = JSON.stringify({ ...filter, limit: 0 });
  useEffect(() => {
    setSelected(new Set());
    setLimit(PAGE);
  }, [filterKey]);

  const page = useAsync(() => loadUpTo(filter), [JSON.stringify(filter)], `transactions:${JSON.stringify(filter)}`);
  const accounts = useQuery(queries.accounts());
  const categories = useQuery(queries.categories());
  const contracts = useQuery(queries.contracts());

  const [reviewing, setReviewing] = useState(params.review === "1");
  const toReview = useAsync(() => api.reviewCount(), [], "review-count");
  const reviewCount = toReview.data ?? 0;
  useEffect(() => {
    if (params.review === "1") setReviewing(true);
  }, [params.review]);

  useDataChanged(() => {
    page.reload();
    accounts.reload();
    toReview.reload();
  });

  const items = page.data?.items ?? [];
  useEffect(() => {
    if (!params.open) return;
    api
      .getTransaction(params.open)
      .then(setSheet)
      .catch((e) => toast.error(errorMessage(e)));
  }, [params.open]);
  const groups = useMemo(() => dayGroups(items), [items]);

  useBackClose(compact && selected.size > 0, () => setSelected(new Set()));
  useEscape(selected.size > 0, () => setSelected(new Set()));

  const toggle = (id: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const accountList = accounts.data ?? [];
  const categoryList = categories.data ?? [];
  const contractList = contracts.data ?? [];
  const extra = categoryIds.length + accountIds.length;
  const hasAny = accountList.some((a) => a.transaction_count > 0);
  const active = Boolean(debounced || period !== "all" || kinds.length || extra || params.contract);
  const filteredData = useRef(active);
  const shownData = useRef(page.data);
  if (page.data !== shownData.current) {
    shownData.current = page.data;
    filteredData.current = active;
  }
  const reset = () => {
    setSearch("");
    setPeriod("all");
    setKinds([]);
    setCategoryIds([]);
    setAccountIds([]);
  };
  const d = page.data;
  const hasMore = Boolean(d && d.total_count > items.length && items.length >= d.requested);

  const root = useRef<HTMLDivElement>(null);
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  useEffect(() => setScroller(root.current?.closest("main") ?? null), []);

  const total = d?.total_count ?? 0;
  const [oldest, setOldest] = useState<string | null>(null);
  useEffect(() => {
    if (!total) return setOldest(null);
    let live = true;
    api
      .listTransactions({ ...filter, limit: 1, offset: total - 1 })
      .then((p) => live && setOldest(p.items[0]?.date ?? null))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [filterKey, total]);
  const newest = items[0]?.date;
  const months = useMemo(() => (newest && oldest ? monthsBetween(newest.slice(0, 7), oldest) : []), [newest, oldest]);

  const [target, setTarget] = useState<string | null>(null);
  const scrollToMonth = (month: string) => {
    const end = `${month}-31`;
    const sections = root.current?.querySelectorAll<HTMLElement>("[data-day]") ?? [];
    const hit = [...sections].find((s) => (s.dataset.day ?? "") <= end);
    hit?.scrollIntoView({ block: "start" });
    return Boolean(hit);
  };
  const jump = async (month: string) => {
    const loadedTo = items[items.length - 1]?.date;
    if (loadedTo && (loadedTo <= `${month}-31` || !hasMore)) {
      scrollToMonth(month);
      return;
    }
    const start = `${month}-01`;
    try {
      const upTo = await api.listTransactions({ ...filter, from: filter.from && filter.from > start ? filter.from : start, limit: 1, offset: 0 });
      setTarget(month);
      setLimit((l) => Math.max(l, upTo.total_count + PAGE));
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  useEffect(() => {
    if (target && !page.loading && scrollToMonth(target)) setTarget(null);
  }, [target, page.data, page.loading]);

  useEffect(() => {
    const el = more.current;
    if (!el || !hasMore || page.loading || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver(([entry]) => entry.isIntersecting && setLimit((l) => l + PAGE), { rootMargin: "400px 0px" });
    io.observe(el);
    return () => io.disconnect();
  }, [hasMore, page.loading]);

  return (
    <div ref={root} className="flex flex-col gap-4">
      <DateScrubber container={scroller} months={months} onJump={jump} />
      <PageHeader
        title={t("Transactions")}
        subtitle={t("Everything that comes in and goes out, sorted by category.")}
        actions={
          <>
            {reviewCount > 0 && (
              <Button
                aria-label={t("To review ({n})", { n: reviewCount })}
                title={t("To review ({n})", { n: reviewCount })}
                icon={<ListChecks className="size-4" />}
                className="max-md:hidden"
                onClick={() => setReviewing(true)}
              >
                <span className="tabular border-l border-line pl-1.5 font-medium">{reviewCount}</span>
              </Button>
            )}
            <Button icon={<Upload className="size-3.5" />} onClick={() => setImporting(true)} disabled={!accountList.length} className="max-md:hidden">
              {t("Import")}
            </Button>
          </>
        }
        primary={{
          label: t("New transaction"),
          icon: <Plus className="size-3.5" />,
          onClick: () => setSheet({ new: true }),
          disabled: !accountList.length,
        }}
      />

      <div className="flex flex-wrap items-center gap-2 max-md:gap-x-1">
        {showSearch && (
          <div className="relative w-full sm:w-auto sm:min-w-48 sm:flex-1">
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t("Search…")}
              enterKeyHint="search"
              className={cx("w-full", dateQuery && "pr-36")}
            />
            {dateQuery && (
              <Badge tone="info" className="pointer-events-none absolute top-1/2 right-1.5 max-w-[8.5rem] -translate-y-1/2 truncate">
                {dateQuery.label}
              </Badge>
            )}
          </div>
        )}
        <Select value={period} onChange={(e) => setPeriod(e.target.value as PeriodKey)} disabled={Boolean(dateQuery)} className="min-w-0 flex-1 sm:w-44 sm:flex-none" aria-label={t("Period")}>
          {custom && <option value="custom">{t("{from} to {to}", { from: date(custom.from), to: date(custom.to) })}</option>}
          {PERIODS.map((p) => (
            <option key={p.key} value={p.key}>
              {p.label}
            </option>
          ))}
        </Select>
        <MultiSelect
          label={t("Type")}
          icon={<Diff className="size-4" />}
          options={[
            { value: "in", label: t("Income") },
            { value: "out", label: t("Expenses") },
            { value: "transfer", label: t("Transfers") },
          ]}
          value={kinds}
          onChange={(v) => setKinds(v as TransactionKind[])}
        />
        <MultiSelect
          label={t("Categories")}
          icon={<Shapes className="size-4" />}
          options={[{ value: NONE, label: t("Uncategorized") }, ...categoryOptions(categoryList).map((o) => ({ value: o.value, label: o.label }))]}
          value={categoryIds}
          onChange={setCategoryIds}
        />
        {accountList.length > 1 && (
          <MultiSelect
            label={t("Accounts")}
            icon={<Wallet className="size-4" />}
            options={accountList.map((a) => ({ value: a.id, label: a.name, count: a.transaction_count }))}
            value={accountIds}
            onChange={setAccountIds}
          />
        )}
        <IconButton
          label={t("Reset filters")}
          onClick={reset}
          aria-hidden={!active}
          tabIndex={active ? undefined : -1}
          className={cx("size-8 text-fg/70 hover:bg-hover hover:text-fg touch:size-11", !active && "invisible max-md:hidden")}
        >
          <X className="size-4" />
        </IconButton>
      </div>

      {selected.size > 0 && (
        <BulkBar
          ids={[...selected]}
          allIds={items.map((tx) => tx.id)}
          categories={categoryOptions(categoryList, undefined, t("Uncategorized"))}
          contracts={contractList}
          resettableIds={new Set(items.filter(canResetTransaction).map((tx) => tx.id))}
          onSelectAll={() => setSelected(new Set(items.map((tx) => tx.id)))}
          onDone={() => setSelected(new Set())}
        />
      )}

      <Card>
        {page.error && (
          <div className="p-4">
            <ErrorNote message={page.error} />
          </div>
        )}
        {page.loading && !d ? (
          <Skeleton rows={8} />
        ) : items.length === 0 ? (
          <Empty
            title={filteredData.current || hasAny ? t("No results") : t("No transactions yet")}
            text={filteredData.current || hasAny ? t("Adjust your search or filters.") : t("Add one by hand or import a CSV export from your bank.")}
          />
        ) : (
          <div>
            {d && (
              <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b border-line px-3 py-2.5 text-xs text-muted md:px-4">
                <span>
                  {t("{n} transactions", { n: d.total_count })}
                </span>
                <span className="tabular flex gap-3">
                  <span className="text-pos">{money(d.income_cents, "EUR", { sign: true })}</span>
                  <span>{money(-d.expense_cents)}</span>
                </span>
              </div>
            )}
            {groups.map((g) => (
              <section key={g.day} data-day={g.day}>
                <header className="sticky top-0 z-[1] flex items-center justify-between border-b border-line bg-subtle px-3 py-1.5 text-xs text-muted md:px-4 touch:py-2">
                  <span>{dayLabel(g.day)}</span>
                  <span className="tabular">{money(g.sum, "EUR", { sign: true })}</span>
                </header>
                <ul>
                  {g.items.map((tx) => (
                    <Row
                      key={tx.id}
                      tx={tx}
                      selected={selected.has(tx.id)}
                      selecting={selected.size > 0}
                      compact={compact}
                      fresh={fresh.has(tx.id)}
                      onToggle={() => toggle(tx.id)}
                      onOpen={() => setSheet(tx)}
                    />
                  ))}
                </ul>
              </section>
            ))}
            {d && hasMore && (
              <div ref={more} className="flex justify-center border-t border-line p-3">
                <Button onClick={() => setLimit((l) => l + PAGE)} loading={page.loading} className="max-md:w-full">
                  {t("Show more ({n} left)", { n: d.total_count - items.length })}
                </Button>
              </div>
            )}
          </div>
        )}
      </Card>

      {reviewCount > 0 && selected.size === 0 && (
        <Button
          variant="primary"
          icon={<ListChecks className="size-3.5 touch:size-5" />}
          className="fixed right-4 bottom-[calc(5.25rem+env(safe-area-inset-bottom))] z-40 shadow-[var(--raised-shadow)] md:hidden"
          onClick={() => setReviewing(true)}
        >
          {t("To review ({n})", { n: reviewCount })}
        </Button>
      )}
      {selected.size > 0 && <div aria-hidden className="h-16 max-md:h-24" />}

      <TransactionSheet target={sheet} accounts={accountList} categories={categoryList} onClose={() => setSheet(null)} />
      <ImportDialog open={importing} onClose={() => setImporting(false)} accounts={accountList} />
      <ReviewDeck open={reviewing} onClose={() => setReviewing(false)} categories={categoryList} />
    </div>
  );
}
