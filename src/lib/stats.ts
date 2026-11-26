import type { CategoryFlow, MonthFlow } from "./api";

export type StatsRange = "6m" | "12m" | "this_year" | "last_year" | "all";

export interface MonthValue {
  month: string;
  cents: number;
}

export interface Spread {
  avg: number;
  median: number;
  min: MonthValue;
  max: MonthValue;
  stdev: number;
  cv: number | null;
}

export interface Summary {
  income: Spread | null;
  expense: Spread | null;
  net: Spread | null;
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

export function statsMonths(range: StatsRange, now: Date, firstMonth: string | null): string[] {
  const y = now.getFullYear();
  const last = monthKey(new Date(y, now.getMonth() - 1, 1));
  switch (range) {
    case "6m":
      return monthRange(monthKey(new Date(y, now.getMonth() - 6, 1)), last);
    case "12m":
      return monthRange(monthKey(new Date(y, now.getMonth() - 12, 1)), last);
    case "this_year":
      return monthRange(`${y}-01`, last);
    case "last_year":
      return monthRange(`${y - 1}-01`, `${y - 1}-12`);
    case "all":
      return firstMonth ? monthRange(firstMonth, last) : [];
  }
}

export function spread(values: MonthValue[]): Spread | null {
  if (values.length === 0) return null;
  const n = values.length;
  const avg = values.reduce((s, v) => s + v.cents, 0) / n;
  const sorted = [...values].sort((a, b) => a.cents - b.cents);
  const mid = Math.floor(n / 2);
  const median = n % 2 ? sorted[mid].cents : (sorted[mid - 1].cents + sorted[mid].cents) / 2;
  const stdev = Math.sqrt(values.reduce((s, v) => s + (v.cents - avg) ** 2, 0) / n);
  const min = values.reduce((a, b) => (b.cents < a.cents ? b : a));
  const max = values.reduce((a, b) => (b.cents > a.cents ? b : a));
  return { avg, median, min, max, stdev, cv: avg === 0 ? null : stdev / Math.abs(avg) };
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
    net: spread(rows.map((r) => ({ month: r.month, cents: r.income - r.expense }))),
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
