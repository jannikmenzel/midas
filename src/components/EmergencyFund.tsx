import type { Reserve } from "../lib/api";
import { money } from "../lib/format";
import { useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { locale, t } from "../lib/i18n";
import { useDataChanged } from "../lib/nav";
import { Card, cx, Skeleton } from "./ui";

export type ReserveStatus = "reached" | "partly" | "low";

export function reserveStatus(r: Reserve): ReserveStatus | null {
  if (r.target_cents === null) return null;
  if (r.liquid_cents >= r.target_cents) return "reached";
  return r.liquid_cents >= r.target_cents / 2 ? "partly" : "low";
}

const STATUS: Record<ReserveStatus, { label: string; tone: string; bar: string }> = {
  reached: { label: t("Reached"), tone: "text-pos", bar: "bg-pos" },
  partly: { label: t("Partly covered"), tone: "text-warn", bar: "bg-warn" },
  low: { label: t("Too low"), tone: "text-neg", bar: "bg-neg" },
};

export function months(n: number): string {
  const rounded = Math.round(n * 10) / 10;
  const text = new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 }).format(rounded);
  return rounded === 1 ? t("1 month") : t("{n} months", { n: text });
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex min-w-0 items-baseline justify-between gap-3 sm:block">
      <dt className="truncate text-xs text-muted">{label}</dt>
      <dd className="tabular shrink-0 text-body font-medium sm:mt-0.5">{value}</dd>
    </div>
  );
}

export function EmergencyFund() {
  const query = useQuery(queries.reserve());
  useDataChanged(query.reload);
  const r = query.data;

  if (!r)
    return (
      <Card title={t("Emergency fund")}>
        <div className="p-4">
          <Skeleton rows={3} />
        </div>
      </Card>
    );

  const status = reserveStatus(r);
  const s = status && STATUS[status];
  const target = r.target_cents ?? 0;
  const share = target > 0 ? Math.min(1, Math.max(0, r.liquid_cents / target)) : 0;
  const gap = target - r.liquid_cents;

  return (
    <Card title={t("Emergency fund")} meta={s && <span className={cx("text-xs", s.tone)}>{s.label}</span>}>
      <div className="flex flex-col gap-4 p-4">
        <div className="flex items-start justify-between gap-4">
          <div className="min-w-0">
            <span className="text-xs text-muted">{t("Available now")}</span>
            <div className="tabular mt-0.5 text-xl leading-7 font-semibold tracking-tight sm:text-2xl sm:leading-8">{money(r.liquid_cents)}</div>
            {r.covered_months !== null && <div className="tabular text-xs text-muted sm:text-body">{t("Lasts {months}", { months: months(r.covered_months) })}</div>}
          </div>
          {r.target_cents !== null && r.target_months !== null && (
            <div className="min-w-0 text-right">
              <span className="text-xs text-muted">{t("Target")}</span>
              <div className="tabular mt-0.5 text-xl leading-7 font-semibold tracking-tight sm:text-2xl sm:leading-8">{money(r.target_cents)}</div>
              <div className="tabular text-xs text-muted sm:text-body">{months(r.target_months)}</div>
            </div>
          )}
        </div>

        {s ? (
          <>
            <div className="flex flex-col gap-2">
              <div className="h-2 overflow-hidden rounded-full bg-subtle" role="meter" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)} aria-label={t("Emergency fund")}>
                <div className={cx("h-full rounded-full", s.bar)} style={{ width: `${share * 100}%` }} />
              </div>
              <p className={cx("tabular text-body", s.tone)}>{gap > 0 ? t("{amount} missing", { amount: money(gap) }) : t("{amount} above target", { amount: money(-gap) })}</p>
            </div>
            <dl className="flex flex-col gap-2 border-t border-line pt-3 sm:grid sm:grid-cols-3 sm:gap-4">
              <Fact label={t("Spending per month")} value={money(r.monthly_expense_cents)} />
              <Fact label={t("Fixed costs per month")} value={money(r.fixed_cents)} />
              <Fact label={t("Income swings by")} value={`± ${Math.round(r.income_swing * 100)} %`} />
            </dl>
          </>
        ) : (
          <p className="text-body text-muted">{t("Midas works out your target once there are three full months of bookings.")}</p>
        )}
      </div>
    </Card>
  );
}
