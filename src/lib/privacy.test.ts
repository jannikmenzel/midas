import { afterEach, describe, expect, it } from "vitest";
import { money } from "./format";
import { MASK, isMasked, setMasked } from "./privacy";

describe("privacy mask", () => {
  afterEach(() => setMasked(false));

  it("shows amounts while off", () => {
    expect(isMasked()).toBe(false);
    expect(money(123456)).toMatch(/1.234,56|1,234.56/);
  });

  it("hides digits and sign but keeps the currency", () => {
    setMasked(true);
    for (const cents of [123456, -99, 0, 100000000]) {
      const text = money(cents, "EUR", { sign: true });
      expect(text).not.toMatch(/[\d+\-−]/);
      expect(text).toContain(MASK);
      expect(text).toContain("€");
    }
    expect(money(5, "EUR")).toBe(money(500000000, "EUR"));
    expect(money(null)).toBe("–");
  });

  it("remembers the choice", () => {
    setMasked(true);
    expect(localStorage.getItem("privacy-mask")).toBe("1");
    setMasked(false);
    expect(localStorage.getItem("privacy-mask")).toBe("0");
  });
});
