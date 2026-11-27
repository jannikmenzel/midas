import { useState, type ReactNode } from "react";
import type { CounterpartyFlow } from "../lib/api";
import { isoDate, money, monthLabel } from "../lib/format";
import { useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { t } from "../lib/i18n";
import { translated } from "../lib/labels";
import { useApp, useDataChanged } from "../lib/nav";
import { categoryStats, monthKey, monthRange, statsMonths, summarize, type CategoryStat, type Spread, type StatsRange } from "../lib/stats";
import { CashflowChart, type MonthRow } from "../components/Cashflow";
import { RowChevron } from "../components/RowChevron";
import { Button, Card, CategoryDot, cx, Dialog, Empty, Field, Kpi, PageHeader, Placeholder, Segmented, Select, Skeleton } from "../components/ui";

type Period = { from: string; to: string };

function RangeDialog({ open, initial, months, onApply, onClose }: { open: boolean; initial: Period; months: string[]; onApply: (p: Period) => void; onClose: () => void }) {
  const [draft, setDraft] = useState(initial);
  const [shown, setShown] = useState(false);
  if (open !== shown) {
    setShown(open);
    if (open) setDraft(initial);
  }
  const options = months.map((m) => (
    <option key={m} value={m}>
      {monthLabel(m)}
    </option>
  ));
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={t("Custom range")}
      footer={
        <>
          <Button onClick={onClose} className="max-md:hidden">
            {t("Cancel")}
          </Button>
          <Button variant="primary" onClick={() => onApply(draft)}>
            {t("Apply")}
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-3">
        <Field label={t("From")}>
          <Select value={draft.from} onChange={(e) => setDraft({ from: e.target.value, to: draft.to < e.target.value ? e.target.value : draft.to })}>
            {options}
          </Select>
        </Field>
        <Field label={t("To")}>
          <Select value={draft.to} onChange={(e) => setDraft({ from: draft.from > e.target.value ? e.target.value : draft.from, to: e.target.value })}>
            {options}
          </Select>
        </Field>
      </div>
    </Dialog>
  );
}

const pct = (share: number) => `${Math.round(share * 100)} %`;
const cents = (value: number) => money(Math.round(value));

function lastDay(month: string) {
  const [y, m] = month.split("-").map(Number);
  return isoDate(new Date(y, m, 0));
}

function SpreadColumn({ label, color, spread }: { label: string; color: string; spread: Spread }) {
  const rows: [string, ReactNode][] = [
    [t("Lowest month"), <MonthAmount key="min" month={spread.min.month} value={spread.min.cents} />],
    [t("Highest month"), <MonthAmount key="max" month={spread.max.month} value={spread.max.cents} />],
    [t("Typical swing"), `± ${cents(spread.stdev)}`],
  ];
  return (
    <div className="px-4 py-3">
      <h3 className="mb-1 flex items-center gap-1.5 text-xs text-muted">
        <span className="inline-block size-2 rounded-sm" style={{ background: color }} />
        {label}
      </h3>
      <dl>
        {rows.map(([k, v]) => (
          <div key={k} className="flex items-baseline justify-between gap-3 py-1 text-body">
            <dt className="text-fg/70">{k}</dt>
            <dd className="tabular text-right">{v}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

function MonthAmount({ month, value }: { month: string; value: number }) {
  return (
    <>
      <span className="mr-1.5 text-xs text-muted">{monthLabel(month)}</span>
      {cents(value)}
    </>
  );
}

function CategoryCard({ title, items, side, period }: { title: string; items: CategoryStat[] | null; side: "income" | "expense"; period: Period }) {
  const { go } = useApp();
  const max = Math.max(1, ...(items ?? []).map((i) => i.avg));
  return (
    <Card title={title} meta={<span className="text-xs text-muted">{t("avg. per month")}</span>}>
      {!items ? (
        <Skeleton rows={5} />
      ) : items.length === 0 ? (
        <Empty title={t("Nothing booked in this period")} />
      ) : (
        <ul className="py-1 lg:columns-2 lg:gap-0">
          {items.map((i) => (
            <li key={i.id ?? "none"} className="break-inside-avoid">
              <button
                type="button"
                onClick={() => go("transactions", { ...(i.id ? { category: i.id } : { uncategorized: "1" }), direction: side === "income" ? "in" : "out", ...period })}
                className="group flex w-full flex-col gap-1.5 px-4 py-2 text-left hover:bg-subtle"
              >
                <span className="flex items-center gap-2 text-body">
                  <CategoryDot color={i.color} />
                  <span className="min-w-0 truncate">{i.name ? translated(i.name, i.builtin) : t("Uncategorized")}</span>
                  <span className="tabular shrink-0 text-xs text-muted">{pct(i.share)}</span>
                  <span className="tabular ml-auto shrink-0 pl-2 text-right">{cents(i.avg)}</span>
                  <RowChevron />
                </span>
                <span className="flex items-center gap-3">
                  <span className="track relative h-1.5 flex-1 rounded-full bg-line">
                    <span
                      className="grain-fill absolute inset-y-0 left-0 rounded-full"
                      style={{ width: `${(i.avg / max) * 100}%`, minWidth: 6, backgroundColor: i.color ?? "var(--muted)" }}
                    />
                  </span>
                  <span className="tabular min-w-24 shrink-0 text-right text-xs whitespace-nowrap text-muted">± {cents(i.stdev)}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function CounterpartyCard({ title, items, side, period }: { title: string; items: CounterpartyFlow[] | null; side: "income" | "expense"; period: Period }) {
  const { go } = useApp();
  const value = (c: CounterpartyFlow) => (side === "income" ? c.income_cents : c.expense_cents);
  const list = (items ?? [])
    .filter((c) => value(c) > 0)
    .sort((a, b) => value(b) - value(a))
    .slice(0, 10);
  return (
    <Card title={title}>
      {!items ? (
        <Skeleton rows={5} />
      ) : list.length === 0 ? (
        <Empty title={t("Nothing booked in this period")} />
      ) : (
        <ul>
          {list.map((c) => (
            <li key={c.name}>
              <button
                type="button"
                onClick={() => go("transactions", { search: c.name, direction: side === "income" ? "in" : "out", ...period })}
                className="group flex w-full items-center gap-3 border-b border-line px-4 py-2.5 text-left last:border-0 hover:bg-subtle"
              >
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-body">{c.name}</span>
                  <span className="text-xs text-muted">{t("{n} transactions", { n: c.count })}</span>
                </span>
                <span className="tabular min-w-24 shrink-0 text-right text-body">{money(value(c))}</span>
                <RowChevron />
              </button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

export default function Statistics() {
  const [range, setRange] = useState<StatsRange | "custom">("12m");
  const [custom, setCustom] = useState<Period | null>(null);
  const [choosing, setChoosing] = useState(false);
  const now = new Date();
  const flow = useQuery(queries.cashflowAll());
  const firstMonth = flow.data?.[0]?.month ?? null;
  const current = monthKey(now);
  const months = range === "custom" ? (custom ? monthRange(custom.from, custom.to) : []) : statsMonths(range, now, firstMonth);
  const from = months.length ? `${months[0]}-01` : isoDate(now);
  const to = months.length ? lastDay(months[months.length - 1]) : isoDate(now);
  const categories = useQuery(queries.categoryFlow(from, to));
  const counterparties = useQuery(queries.topCounterparties(from, to));
  useDataChanged(flow.reload);
  useDataChanged(categories.reload);
  useDataChanged(counterparties.reload);

  const period = { from, to };
  const summary = flow.data ? summarize(flow.data, months) : null;
  const hasData = Boolean(summary?.income?.max.cents || summary?.expense?.max.cents);
  const ready = categories.data && !categories.loading;
  const expenseCats = ready ? categoryStats(categories.data!, months, "expense") : null;
  const incomeCats = ready ? categoryStats(categories.data!, months, "income") : null;
  const payees = counterparties.data && !counterparties.loading ? counterparties.data : null;

  const year = now.getFullYear();
  const ranges: { value: StatsRange | "custom"; label: string }[] = [
    { value: "6m", label: t("6 mo.") },
    { value: "12m", label: t("12 mo.") },
    { value: "this_year", label: String(year) },
    { value: "last_year", label: String(year - 1) },
    { value: "all", label: t("All") },
    { value: "custom", label: t("Time range") },
  ];
  const pick = (v: StatsRange | "custom") => (v === "custom" ? setChoosing(true) : setRange(v));
  const picker = <Segmented items={ranges} value={range} onChange={pick} />;
  const selectable = monthRange(firstMonth && firstMonth < current ? firstMonth : current, current).reverse();
  const subtitle = months.length
    ? t(range === "last_year" || range === "custom" ? "{from} to {to}" : "{from} to {to}, without the current month", { from: monthLabel(months[0]), to: monthLabel(months[months.length - 1]) })
    : "";

  const chart: MonthRow[] = months.map((month) => {
    const m = flow.data?.find((row) => row.month === month);
    const income = m?.income_cents ?? 0;
    const expenses = m?.expense_cents ?? 0;
    return { month, revenue_cents: income, expenses_cents: expenses, profit_cents: income - expenses };
  });

  const net = summary?.net;
  const rate = summary?.rate ?? null;

  return (
    <div className="flex flex-col gap-4">
      <PageHeader title={t("Statistics")} subtitle={subtitle} actions={<div className="max-md:hidden">{picker}</div>} />
      <div className="-mt-1 flex md:hidden [&>*]:flex-1" role="group" aria-label={t("Time range")}>
        {picker}
      </div>
      <RangeDialog
        open={choosing}
        initial={custom ?? { from: months[0] ?? current, to: months[months.length - 1] ?? current }}
        months={selectable}
        onApply={(p) => {
          setCustom(p);
          setRange("custom");
          setChoosing(false);
        }}
        onClose={() => setChoosing(false)}
      />
      {flow.data && !hasData ? (
        <Card>
          <Empty title={months.length ? t("Nothing booked in this period") : t("Not enough data yet")} text={months.length ? undefined : t("Statistics start with the first full month of transactions.")} />
        </Card>
      ) : (
        <>
          <div className="grid grid-cols-2 gap-3 md:grid-cols-4 md:gap-4">
            <Kpi
              label={t("Avg. income per month")}
              value={summary?.income ? cents(summary.income.avg) : <Placeholder className="w-[9ch]" />}
              sub={summary?.income ? t("Median {amount}", { amount: cents(summary.income.median) }) : <Placeholder className="w-[12ch]" />}
            />
            <Kpi
              label={t("Avg. spending per month")}
              value={summary?.expense ? cents(summary.expense.avg) : <Placeholder className="w-[9ch]" />}
              sub={summary?.expense ? t("Median {amount}", { amount: cents(summary.expense.median) }) : <Placeholder className="w-[12ch]" />}
            />
            <Kpi
              label={t("Savings rate")}
              tone={rate === null ? undefined : rate >= 0 ? "pos" : "neg"}
              value={summary ? (rate === null ? "–" : pct(rate)) : <Placeholder className="w-[5ch]" />}
              sub={
                net ? (
                  <span className={cx("block truncate", net.avg < 0 && "text-neg")}>
                    {t(net.avg >= 0 ? "{amount} left" : "{amount} short", { amount: cents(Math.abs(net.avg)) })}
                  </span>
                ) : (
                  <Placeholder className="w-[14ch]" />
                )
              }
            />
            <Kpi
              label={t("Spending varies by")}
              value={summary?.expense ? `± ${cents(summary.expense.stdev)}` : <Placeholder className="w-[9ch]" />}
              sub={summary?.expense ? (summary.expense.cv === null ? "–" : t("{pct} % around the average", { pct: Math.round(summary.expense.cv * 100) })) : <Placeholder className="w-[14ch]" />}
            />
          </div>

          <section className="surface overflow-hidden rounded-[10px] border border-line bg-panel" aria-label={t("Income and spending")}>
            <div className="px-4 pt-5 pb-3">{flow.data ? <CashflowChart months={chart} highlight={() => true} currency="EUR" /> : <Skeleton height={264} />}</div>
          </section>

          <Card title={t("Month to month")}>
            {summary?.income && summary.expense ? (
              <div className="grid divide-y divide-line md:grid-cols-2 md:divide-x md:divide-y-0">
                <SpreadColumn label={t("Income")} color="var(--pos)" spread={summary.income} />
                <SpreadColumn label={t("Expenses")} color="var(--neg)" spread={summary.expense} />
              </div>
            ) : (
              <Skeleton rows={3} />
            )}
          </Card>

          <CategoryCard title={t("Spending by category")} items={expenseCats} side="expense" period={period} />
          <CategoryCard title={t("Income by category")} items={incomeCats} side="income" period={period} />

          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            <CounterpartyCard title={t("Biggest payees")} items={payees} side="expense" period={period} />
            <CounterpartyCard title={t("Biggest payers")} items={payees} side="income" period={period} />
          </div>
        </>
      )}
    </div>
  );
}
