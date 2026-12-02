import { useState, type CSSProperties } from "react";
import { ArrowRight, Plus, RefreshCw, Wallet } from "lucide-react";
import { errorMessage } from "../lib/api";
import { date, money, pctChange } from "../lib/format";
import { useQuery } from "../lib/hooks";
import { cashflowStart, queries } from "../lib/queries";
import { locale, t } from "../lib/i18n";
import { translated } from "../lib/labels";
import { useApp, useDataChanged } from "../lib/nav";
import { requestAllBankSync } from "../components/BankSync";
import { syncWealthfolio, wealthfolioReady } from "../components/Wealthfolio";
import { AccountSheet, type AccountTarget } from "../components/AccountSheet";
import { CashflowChart, type MonthRow } from "../components/Cashflow";
import { Amount, AnimatedMoney, Button, Card, CategoryBadge, CategoryDot, cx, Empty, Kpi, PageHeader, Placeholder, Skeleton, useToast } from "../components/ui";

function monthKey(d: Date) {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}

function Trend({ current, previous, invert = false }: { current: number; previous: number; invert?: boolean }) {
  const p = pctChange(current, previous);
  if (p === null) return <span>{t("no comparison")}</span>;
  const good = invert ? p <= 0 : p >= 0;
  return <span className={good ? "text-pos" : "text-neg"}>{t("{pct} % vs. last month", { pct: `${p >= 0 ? "+" : ""}${p.toFixed(0)}` })}</span>;
}

function AllButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <Button size="sm" variant="ghost" onClick={onClick}>
      {label} <ArrowRight className="size-3" />
    </Button>
  );
}

function SpendingCard() {
  const { go } = useApp();
  const spend = useQuery(queries.spending());
  useDataChanged(spend.reload);
  const items = spend.data ?? [];
  const total = items.reduce((s, i) => s + i.cents, 0);
  const max = Math.max(1, ...items.map((i) => i.cents));
  return (
    <Card className="flex flex-col" title={t("Spending this month")} actions={<span className="tabular text-xs text-muted">{money(total)}</span>}>
      {!spend.data ? (
        <Skeleton rows={5} />
      ) : items.length === 0 ? (
        <div className="flex flex-1 flex-col justify-center">
          <Empty title={t("No spending yet this month")} />
        </div>
      ) : (
        <ul className="py-1">
          {items.slice(0, 7).map((i) => (
            <li key={i.id ?? "none"}>
              <button
                type="button"
                onClick={() => go("transactions", { ...(i.id ? { category: i.id } : { uncategorized: "1" }), period: "this_month" })}
                className="group flex w-full flex-col gap-1.5 px-4 py-2 text-left hover:bg-subtle"
              >
                <span className="flex items-center gap-2 text-body">
                  <CategoryDot color={i.color} />
                  <span className="min-w-0 truncate">{i.name ? translated(i.name, i.builtin) : t("Uncategorized")}</span>
                  <span className="tabular shrink-0 text-xs text-muted">{Math.round((i.cents / Math.max(1, total)) * 100)} %</span>
                  <span className="tabular ml-auto shrink-0 pl-2 text-right">{money(i.cents)}</span>
                </span>
                <span className="track relative h-1.5 rounded-full bg-line">
                  <span
                    className="grain-fill absolute inset-y-0 left-0 rounded-full"
                    style={{ width: `${(i.cents / max) * 100}%`, minWidth: 6, backgroundColor: i.color ?? "var(--muted)" }}
                  />
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

function CashflowSection() {
  const { go } = useApp();
  const now = new Date();
  const from = cashflowStart();
  const flow = useQuery(queries.cashflow());
  useDataChanged(flow.reload);
  const months: MonthRow[] = Array.from({ length: 12 }, (_, i) => {
    const key = monthKey(new Date(from.getFullYear(), from.getMonth() + i, 1));
    const m = flow.data?.find((row) => row.month === key);
    const income = m?.income_cents ?? 0;
    const expenses = m?.expense_cents ?? 0;
    return { month: key, revenue_cents: income, expenses_cents: expenses, profit_cents: income - expenses };
  });
  return (
    <section className="surface overflow-hidden rounded-[10px] border border-line bg-panel" aria-label={t("Income and spending")}>
      <div className="px-4 pt-5 pb-3">
        {!flow.data ? (
          <Skeleton height={264} />
        ) : flow.data.length === 0 ? (
          <Empty title={t("No transactions yet")} />
        ) : (
          <CashflowChart months={months} highlight={(m) => m === monthKey(now)} currency="EUR" action={<AllButton label={t("Statistics")} onClick={() => go("statistics")} />} />
        )}
      </div>
    </section>
  );
}

function UpcomingCard() {
  const { go } = useApp();
  const overview = useQuery(queries.contractOverview());
  useDataChanged(overview.reload);
  const items = overview.data?.upcoming ?? [];
  return (
    <Card title={t("Coming up")} actions={<AllButton label={t("Contracts")} onClick={() => go("contracts")} />}>
      {!overview.data ? (
        <Skeleton rows={3} />
      ) : items.length === 0 ? (
        <Empty title={t("Nothing due in the next 30 days")} />
      ) : (
        <ul>
          {items.slice(0, 6).map((u) => (
            <li key={`${u.contract_id}-${u.date}`} className="border-b border-line last:border-0" style={u.color ? ({ "--tint": u.color } as CSSProperties) : undefined}>
              <button
                type="button"
                onClick={() => go("contracts")}
                className={cx(
                  "group flex w-full items-center gap-3 px-3 py-2.5 text-left md:px-4 touch:py-3",
                  u.color
                    ? "bg-[color-mix(in_srgb,var(--tint)_7%,transparent)] hover:bg-[color-mix(in_srgb,var(--tint)_13%,transparent)] active:bg-[color-mix(in_srgb,var(--tint)_13%,transparent)]"
                    : "hover:bg-subtle active:bg-subtle",
                )}
              >
                <span className="flex size-3.5 shrink-0 items-center justify-center touch:size-5">
                  <CategoryDot color={u.color} />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-body">{u.name}</span>
                  <span className="mt-1 flex min-w-0 items-center gap-1.5 text-xs text-muted">
                    {u.category_name ? (
                      <CategoryBadge color={u.color}>{translated(u.category_name, u.category_builtin)}</CategoryBadge>
                    ) : (
                      <span className="text-warn">{t("Uncategorized")}</span>
                    )}
                  </span>
                </span>
                <span className="flex shrink-0 flex-col items-end gap-0.5">
                  <Amount cents={u.amount_cents} currency={u.currency} className="text-body" />
                  <span className="text-2xs text-muted">{date(u.date)}</span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

export default function Overview() {
  const { go } = useApp();
  const toast = useToast();
  const [sheet, setSheet] = useState<AccountTarget>(null);
  const accounts = useQuery(queries.accounts());
  const worth = useQuery(queries.netWorth());
  const page = useQuery(queries.monthTotals("this_month"));
  const previous = useQuery(queries.monthTotals("last_month"));
  const banks = useQuery(queries.syncableBanks());
  const wealthfolio = useQuery(queries.wealthfolio());
  useDataChanged(accounts.reload);
  useDataChanged(worth.reload);
  useDataChanged(page.reload);
  useDataChanged(previous.reload);
  useDataChanged(banks.reload);
  useDataChanged(wealthfolio.reload);

  const list = accounts.data ?? [];
  const p = page.data;
  const prev = previous.data;
  const canSync = Boolean(banks.data?.length) || wealthfolioReady(wealthfolio.data);
  const syncAllAccounts = () => {
    requestAllBankSync().catch((e) => toast.error(errorMessage(e)));
    if (wealthfolioReady(wealthfolio.data)) syncWealthfolio(toast).catch((e) => toast.error(errorMessage(e)));
  };

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title={t("Overview")}
        subtitle={new Date().toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" })}
        actions={
          canSync && (
            <Button
              variant="ghost"
              aria-label={t("Sync all accounts")}
              title={t("Sync all accounts")}
              icon={<RefreshCw className="size-4 touch:size-5" />}
              className="md:hidden"
              onClick={syncAllAccounts}
            />
          )
        }
        primary={!(accounts.data && list.length === 0) ? { label: t("New transaction"), icon: <Plus className="size-3.5" />, onClick: () => go("transactions", { new: "1" }) } : undefined}
      />
      {accounts.data && list.length === 0 ? (
        <Card>
          <Empty
            icon={<Wallet className="size-6" />}
            title={t("Welcome to Midas")}
            text={t("Start with your first account. Everything stays on this device.")}
            action={
              <Button variant="primary" icon={<Plus className="size-3.5" />} onClick={() => setSheet({ kind: "checking" })}>
                {t("Add account")}
              </Button>
            }
          />
        </Card>
      ) : (
        <>
          <div className="grid grid-cols-2 gap-3 md:grid-cols-3 md:gap-4">
            <Kpi
              className="col-span-2 md:col-span-1"
              label={t("Net worth")}
              value={worth.data ? <AnimatedMoney cents={worth.data.total_cents} /> : <Placeholder className="w-[10ch]" />}
              sub={worth.data ? t("{amount} in securities", { amount: money(worth.data.securities_cents, "EUR", { compact: true }) }) : <Placeholder className="w-[18ch]" />}
              onClick={() => go("wealth")}
            />
            <Kpi
              label={t("Income this month")}
              value={p ? <AnimatedMoney cents={p.income_cents} /> : <Placeholder className="w-[9ch]" />}
              sub={p && prev ? <Trend current={p.income_cents} previous={prev.income_cents} /> : <Placeholder className="w-[14ch]" />}
              onClick={() => go("transactions", { period: "this_month", direction: "in" })}
            />
            <Kpi
              label={t("Spending this month")}
              value={p ? <AnimatedMoney cents={p.expense_cents} /> : <Placeholder className="w-[9ch]" />}
              sub={p && prev ? <Trend current={p.expense_cents} previous={prev.expense_cents} invert /> : <Placeholder className="w-[14ch]" />}
              onClick={() => go("transactions", { period: "this_month", direction: "out" })}
            />
          </div>
          <CashflowSection />
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            <SpendingCard />
            <UpcomingCard />
          </div>
        </>
      )}
      <AccountSheet target={sheet} onClose={() => setSheet(null)} />
    </div>
  );
}
