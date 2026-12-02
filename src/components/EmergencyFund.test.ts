import { describe, expect, it } from "vitest";
import type { Reserve } from "../lib/api";
import { months, reserveStatus } from "./EmergencyFund";

const reserve = (liquid_cents: number, target_cents: number | null): Reserve => ({
  liquid_cents,
  accounts: [],
  months_of_data: 12,
  monthly_expense_cents: 100_000,
  monthly_income_cents: 150_000,
  fixed_cents: 50_000,
  income_swing: 0.2,
  swing_months: 0.5,
  fixed_months: 0.5,
  target_months: target_cents === null ? null : 4,
  target_cents,
  covered_months: liquid_cents / 100_000,
});

describe("reserveStatus", () => {
  it("is reached at or above the target", () => {
    expect(reserveStatus(reserve(400_000, 400_000))).toBe("reached");
  });

  it("is partly covered from half the target", () => {
    expect(reserveStatus(reserve(200_000, 400_000))).toBe("partly");
  });

  it("is too low below half the target", () => {
    expect(reserveStatus(reserve(199_999, 400_000))).toBe("low");
  });

  it("has no status without a target", () => {
    expect(reserveStatus(reserve(500_000, null))).toBeNull();
  });
});

describe("months", () => {
  it("rounds to one decimal and keeps the singular", () => {
    expect(months(4.46)).toBe("4.5 months");
    expect(months(1.02)).toBe("1 month");
  });
});
