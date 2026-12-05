import { type CategoryFlow, type MonthFlow } from "./api";


export interface MonthValue {
  month: string;
  cents: number;
}

export interface Spread {
  avg: number;
  min: MonthValue;
  max: MonthValue;
  stdev: number;
}

export interface Summary {
  income: Spread | null;
  expense: Spread | null;
  rate: number | null;
}

export interface CategoryStat {
  id: string | null;
  name: string | null;
  color: string | null;
  builtin: boolean;
  total: number;
  avg: number;
  share: number;
  stdev: number;
}

export const monthKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;

export function monthRange(from: string, to: string): string[] {
  const out: string[] = [];
  let [y, m] = from.split("-").map(Number);
  const end = to.split("-").map(Number);
  while (y < end[0] || (y === end[0] && m <= end[1])) {
    out.push(`${y}-${String(m).padStart(2, "0")}`);
    m++;
    if (m > 12) {
      m = 1;
      y++;
    }
  }
  return out;
}

function lastFullMonth(now: Date): string {
  return monthKey(new Date(now.getFullYear(), now.getMonth() - 1, 1));
}

export function statsMonths(now: Date, firstMonth: string | null): string[] {
  return firstMonth ? monthRange(firstMonth, lastFullMonth(now)) : [];
}

export type ChartStep = "month" | "quarter" | "year";

export interface FlowRow {
  month: string;
  revenue_cents: number;
  expenses_cents: number;
  profit_cents: number;
}

export function chartStep(months: number): ChartStep {
  return months > 96 ? "year" : months > 36 ? "quarter" : "month";
}

function bucket(month: string, step: ChartStep): string {
  const [y, m] = month.split("-");
  return step === "year" ? y : step === "quarter" ? `${y}-Q${Math.ceil(Number(m) / 3)}` : month;
}

export function groupFlow(rows: FlowRow[], step: ChartStep): FlowRow[] {
  if (step === "month") return rows;
  const groups = new Map<string, FlowRow[]>();
  for (const row of rows) {
    const key = bucket(row.month, step);
    groups.set(key, [...(groups.get(key) ?? []), row]);
  }
  return [...groups].map(([key, list]) => {
    const avg = (pick: (r: FlowRow) => number) => Math.round(list.reduce((s, r) => s + pick(r), 0) / list.length);
    return { month: key, revenue_cents: avg((r) => r.revenue_cents), expenses_cents: avg((r) => r.expenses_cents), profit_cents: avg((r) => r.profit_cents) };
  });
}

export function lastMonths(n: number, now: Date): { from: string; to: string } {
  return { from: monthKey(new Date(now.getFullYear(), now.getMonth() - n, 1)), to: lastFullMonth(now) };
}

export function spread(values: MonthValue[]): Spread | null {
  if (values.length === 0) return null;
  const n = values.length;
  const avg = values.reduce((s, v) => s + v.cents, 0) / n;
  const stdev = Math.sqrt(values.reduce((s, v) => s + (v.cents - avg) ** 2, 0) / n);
  const min = values.reduce((a, b) => (b.cents < a.cents ? b : a));
  const max = values.reduce((a, b) => (b.cents > a.cents ? b : a));
  return { avg, min, max, stdev };
}

export function savingsRate(income: number, expense: number): number | null {
  return income > 0 ? (income - expense) / income : null;
}

export function summarize(flow: MonthFlow[], months: string[]): Summary {
  const byMonth = new Map(flow.map((f) => [f.month, f]));
  const rows = months.map((month) => {
    const f = byMonth.get(month);
    return { month, income: f?.income_cents ?? 0, expense: f?.expense_cents ?? 0 };
  });
  const income = rows.reduce((s, r) => s + r.income, 0);
  const expense = rows.reduce((s, r) => s + r.expense, 0);
  return {
    income: spread(rows.map((r) => ({ month: r.month, cents: r.income }))),
    expense: spread(rows.map((r) => ({ month: r.month, cents: r.expense }))),
    rate: savingsRate(income, expense),
  };
}

export function categoryStats(flow: CategoryFlow[], months: string[], side: "income" | "expense"): CategoryStat[] {
  const inRange = new Set(months);
  const groups = new Map<string, { first: CategoryFlow; byMonth: Map<string, number> }>();
  for (const f of flow) {
    const cents = side === "income" ? f.income_cents : f.expense_cents;
    if (!inRange.has(f.month) || cents === 0) continue;
    const key = f.id ?? "";
    const g = groups.get(key) ?? { first: f, byMonth: new Map<string, number>() };
    g.byMonth.set(f.month, (g.byMonth.get(f.month) ?? 0) + cents);
    groups.set(key, g);
  }
  const all = [...groups.values()].reduce((s, g) => s + [...g.byMonth.values()].reduce((a, b) => a + b, 0), 0);
  return [...groups.values()]
    .map(({ first, byMonth }) => {
      const s = spread(months.map((month) => ({ month, cents: byMonth.get(month) ?? 0 })))!;
      const total = [...byMonth.values()].reduce((a, b) => a + b, 0);
      return { id: first.id, name: first.name, color: first.color, builtin: first.builtin, total, avg: s.avg, share: all ? total / all : 0, stdev: s.stdev };
    })
    .sort((a, b) => b.total - a.total);
}
