import { describe, expect, test } from "vitest";
import { MICROS, parseDecimal, percent, QTY, toInput } from "./units";

describe("parseDecimal", () => {
  test("reads quantities with up to eight decimals", () => {
    expect(parseDecimal("1.5", 8)).toBe(1.5 * QTY);
    expect(parseDecimal("0,12345678", 8)).toBe(12_345_678);
    expect(parseDecimal("12", 8)).toBe(12 * QTY);
  });

  test("reads prices with grouping", () => {
    expect(parseDecimal("1,234.56", 6)).toBe(1234.56 * MICROS);
    expect(parseDecimal("1.234,56", 6)).toBe(1234.56 * MICROS);
    expect(parseDecimal("101,5", 6)).toBe(101.5 * MICROS);
  });

  test("rejects too many decimals and empty input", () => {
    expect(parseDecimal("0,1234567891", 8)).toBeNull();
    expect(parseDecimal("", 2)).toBeNull();
    expect(parseDecimal("-3", 2)).toBe(-300);
  });
});

test("toInput trims trailing zeros", () => {
  expect(toInput(1.5 * QTY, QTY, 8)).toBe("1.5");
  expect(toInput(null, QTY, 8)).toBe("");
});

test("percent shows a sign", () => {
  expect(percent(12.345)).toBe("+12.35 %");
  expect(percent(null)).toBe("–");
});
