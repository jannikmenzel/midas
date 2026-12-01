import { describe, expect, test } from "vitest";
import { categoryStats, chartStep, groupFlow, lastMonths, monthRange, savingsRate, spread, statsMonths, summarize } from "./stats";

describe("monthRange", () => {
  test("lists every month inclusive across years", () => {
    expect(monthRange("2025-11", "2026-02")).toEqual(["2025-11", "2025-12", "2026-01", "2026-02"]);
    expect(monthRange("2026-03", "2026-03")).toEqual(["2026-03"]);
    expect(monthRange("2026-04", "2026-03")).toEqual([]);
  });
});

describe("chart grouping", () => {
  const row = (month: string, revenue: number, expenses: number) => ({ month, revenue_cents: revenue, expenses_cents: expenses, profit_cents: revenue - expenses });

  test("keeps months up to three years and groups longer ranges", () => {
    expect(chartStep(36)).toBe("month");
    expect(chartStep(37)).toBe("quarter");
    expect(chartStep(96)).toBe("quarter");
    expect(chartStep(97)).toBe("year");
  });

  test("shows the monthly average of each quarter, also for partial ones", () => {
    const rows = [row("2024-02", 300, 100), row("2024-03", 100, 300), row("2024-04", 900, 0)];
    expect(groupFlow(rows, "quarter")).toEqual([row("2024-Q1", 200, 200), row("2024-Q2", 900, 0)]);
    expect(groupFlow(rows, "year")).toEqual([row("2024", 433, 133)]);
    expect(groupFlow(rows, "month")).toBe(rows);
  });
});

describe("statsMonths", () => {
  const now = new Date(2026, 10, 26);

  test("covers completed months from the first month with data", () => {
    expect(statsMonths(now, "2026-08")).toEqual(["2026-08", "2026-09", "2026-10"]);
    expect(statsMonths(now, null)).toEqual([]);
  });
});

describe("lastMonths", () => {
  test("ends with the last completed month", () => {
    const now = new Date(2026, 0, 15);
    expect(lastMonths(1, now)).toEqual({ from: "2025-12", to: "2025-12" });
    expect(lastMonths(3, now)).toEqual({ from: "2025-10", to: "2025-12" });
    expect(lastMonths(12, now)).toEqual({ from: "2025-01", to: "2025-12" });
  });
});

describe("spread", () => {
  test("describes how much monthly values move", () => {
    const s = spread([
      { month: "2026-01", cents: 1000 },
      { month: "2026-02", cents: 3000 },
      { month: "2026-03", cents: 2000 },
      { month: "2026-04", cents: 2000 },
    ])!;
    expect(s.avg).toBe(2000);
    expect(s.min).toEqual({ month: "2026-01", cents: 1000 });
    expect(s.max).toEqual({ month: "2026-02", cents: 3000 });
    expect(s.stdev).toBeCloseTo(707.1, 1);
  });

  test("is empty without values", () => {
    expect(spread([])).toBeNull();
  });
});

describe("savingsRate", () => {
  test("is the share of income that was not spent", () => {
    expect(savingsRate(300000, 240000)).toBeCloseTo(0.2);
    expect(savingsRate(100000, 150000)).toBeCloseTo(-0.5);
    expect(savingsRate(0, 5000)).toBeNull();
  });
});

describe("summarize", () => {
  test("fills months without bookings with zero", () => {
    const s = summarize(
      [
        { month: "2026-01", income_cents: 300000, expense_cents: 200000 },
        { month: "2026-03", income_cents: 300000, expense_cents: 250000 },
        { month: "2026-04", income_cents: 999999, expense_cents: 999999 },
      ],
      ["2026-01", "2026-02", "2026-03"],
    );
    expect(s.income!.avg).toBe(200000);
    expect(s.expense!.avg).toBe(150000);
    expect(s.income!.min).toEqual({ month: "2026-02", cents: 0 });
    expect(s.rate).toBeCloseTo(0.25);
  });
});

describe("categoryStats", () => {
  const flow = [
    { month: "2026-01", id: "food", name: "Food", color: "#c27c3a", builtin: true, income_cents: 0, expense_cents: 30000 },
    { month: "2026-02", id: "food", name: "Food", color: "#c27c3a", builtin: true, income_cents: 1000, expense_cents: 50000 },
    { month: "2026-02", id: "housing", name: "Housing", color: "#555", builtin: true, income_cents: 0, expense_cents: 90000 },
    { month: "2026-02", id: null, name: null, color: null, builtin: false, income_cents: 0, expense_cents: 10000 },
    { month: "2026-01", id: "salary", name: "Salary", color: "#2b7c64", builtin: true, income_cents: 250000, expense_cents: 0 },
    { month: "2025-12", id: "food", name: "Food", color: "#c27c3a", builtin: true, income_cents: 0, expense_cents: 77777 },
  ];
  const months = ["2026-01", "2026-02"];

  test("ranks expense categories by total within the range", () => {
    const out = categoryStats(flow, months, "expense");
    expect(out.map((c) => c.id)).toEqual(["housing", "food", null]);
    const food = out[1];
    expect(food.total).toBe(80000);
    expect(food.avg).toBe(40000);
    expect(food.share).toBeCloseTo(80000 / 180000);
    expect(food.stdev).toBe(10000);
    expect(out[0].stdev).toBe(45000);
  });

  test("income side only keeps categories with income", () => {
    const out = categoryStats(flow, months, "income");
    expect(out.map((c) => [c.id, c.total])).toEqual([
      ["salary", 250000],
      ["food", 1000],
    ]);
  });
});
