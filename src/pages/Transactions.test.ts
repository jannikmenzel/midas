import { describe, expect, it, vi } from "vitest";

const calls: { limit?: number; offset?: number }[] = [];
const TOTAL = 1965;

vi.mock("../lib/api", async (original) => ({
  ...(await original<typeof import("../lib/api")>()),
  api: {
    listTransactions: async (f: { limit?: number; offset?: number }) => {
      calls.push({ limit: f.limit, offset: f.offset });
      const limit = Math.min(f.limit ?? 100, 1000);
      const offset = f.offset ?? 0;
      const items = Array.from({ length: Math.max(0, Math.min(limit, TOTAL - offset)) }, (_, i) => ({ id: String(offset + i) }));
      return { items, total_count: TOTAL, income_cents: 0, expense_cents: 0 };
    },
  },
}));

const { loadUpTo } = await import("./Transactions");

describe("loadUpTo", () => {
  it("loads past the backend limit of 1000 in chunks", async () => {
    calls.length = 0;
    const page = await loadUpTo({ limit: 1100 });
    expect(page.items).toHaveLength(1100);
    expect(page.items[1099].id).toBe("1099");
    expect(calls).toEqual([
      { limit: 1000, offset: 0 },
      { limit: 100, offset: 1000 },
    ]);
  });

  it("stops at the end of the list", async () => {
    const page = await loadUpTo({ limit: 5000 });
    expect(page.items).toHaveLength(TOTAL);
    expect(page.requested).toBe(5000);
  });
});
