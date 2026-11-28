import { describe, expect, it } from "vitest";
import { parseDateQuery } from "./datequery";

const today = new Date(2026, 10, 27);
const range = (q: string) => {
  const r = parseDateQuery(q, today);
  return r && [r.from, r.to, r.rest];
};

describe("parseDateQuery", () => {
  it("reads days", () => {
    expect(range("25.11.2024")).toEqual(["2024-11-25", "2024-11-25", ""]);
    expect(range("25.11.24")).toEqual(["2024-11-25", "2024-11-25", ""]);
    expect(range("2024-11-25")).toEqual(["2024-11-25", "2024-11-25", ""]);
    expect(range("31.02.2024")).toBeNull();
  });

  it("reads months in numbers and words", () => {
    expect(range("11.2024")).toEqual(["2024-11-01", "2024-11-30", ""]);
    expect(range("2/2024")).toEqual(["2024-02-01", "2024-02-29", ""]);
    expect(range("2024-11")).toEqual(["2024-11-01", "2024-11-30", ""]);
    expect(range("November 2024")).toEqual(["2024-11-01", "2024-11-30", ""]);
    expect(range("nov 24")).toEqual(["2024-11-01", "2024-11-30", ""]);
    expect(range("März")).toEqual(["2026-03-01", "2026-03-31", ""]);
    expect(range("dezember")).toEqual(["2025-12-01", "2025-12-31", ""]);
  });

  it("reads years and keeps the rest as text search", () => {
    expect(range("2024")).toEqual(["2024-01-01", "2024-12-31", ""]);
    expect(range("Rewe November 2024")).toEqual(["2024-11-01", "2024-11-30", "Rewe"]);
    expect(range("Amazon 2025")).toEqual(["2025-01-01", "2025-12-31", "Amazon"]);
  });

  it("leaves names and plain text alone", () => {
    expect(range("Jan Müller")).toBeNull();
    expect(range("Mailbox")).toBeNull();
    expect(range("Markt")).toBeNull();
    expect(range("12,50")).toBeNull();
    expect(range("Kundennummer 1234567890")).toBeNull();
  });
});
