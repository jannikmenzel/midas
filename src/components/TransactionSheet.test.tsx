import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ToastProvider } from "@mid/ui";
import { type Transaction } from "../lib/api";
import { AppContext } from "../lib/nav";
import { TransactionSheet } from "./TransactionSheet";

const { store, getTransaction, listTransactions, linkRefunds, unlinkRefund, transferCandidates, linkTransfers, unlinkTransfer, resetTransaction, listContracts, counterparties, saveTransaction } = vi.hoisted(() => ({
  store: new Map<string, Transaction>(),
  getTransaction: vi.fn(),
  listTransactions: vi.fn(),
  linkRefunds: vi.fn(),
  unlinkRefund: vi.fn(),
  transferCandidates: vi.fn(),
  linkTransfers: vi.fn(),
  unlinkTransfer: vi.fn(),
  resetTransaction: vi.fn(),
  listContracts: vi.fn(async () => []),
  counterparties: vi.fn(async () => []),
  saveTransaction: vi.fn(),
}));

vi.mock("../lib/api", async (original) => {
  const mod = await original<typeof import("../lib/api")>();
  return { ...mod, api: { ...mod.api, getTransaction, listTransactions, linkRefunds, unlinkRefund, transferCandidates, linkTransfers, unlinkTransfer, resetTransaction, listContracts, counterparties, saveTransaction } };
});

const app = {
  route: "transactions",
  params: {},
  go: () => {},
  settings: {},
  reloadSettings: async () => {},
  theme: "system",
  setTheme: () => {},
  openSearch: () => {},
} as never;

function show(target: Transaction) {
  render(
    <AppContext.Provider value={app}>
      <ToastProvider>
        <TransactionSheet target={target} accounts={[]} categories={[]} onClose={() => {}} />
      </ToastProvider>
    </AppContext.Provider>,
  );
}

const tx = (id: string, amount_cents: number, counterparty: string, refund_peer_id: string | null = null) =>
  ({ id, date: "2026-03-01", amount_cents, currency: "EUR", counterparty, refund_peer_id, status: "booked" }) as Transaction;

beforeEach(() => {
  vi.clearAllMocks();
  store.clear();
  getTransaction.mockImplementation(async (id: string) => store.get(id));
  listTransactions.mockImplementation(async () => ({
    items: [...store.values()],
    total_count: store.size,
    excluded_count: 0,
    income_cents: 0,
    expense_cents: 0,
  }));
  linkRefunds.mockImplementation(async (first: string, second: string) => {
    store.set(first, { ...store.get(first)!, refund_peer_id: second });
    store.set(second, { ...store.get(second)!, refund_peer_id: first });
  });
  transferCandidates.mockImplementation(async (id: string) =>
    [...store.values()].filter((o) => o.id !== id && o.account_id !== store.get(id)?.account_id && o.amount_cents === -store.get(id)!.amount_cents && !o.transfer_peer_id),
  );
  linkTransfers.mockImplementation(async (first: string, second: string) => {
    store.set(first, { ...store.get(first)!, transfer_peer_id: second });
    store.set(second, { ...store.get(second)!, transfer_peer_id: first });
  });
  unlinkTransfer.mockImplementation(async (id: string) => {
    const peer = store.get(id)?.transfer_peer_id;
    store.set(id, { ...store.get(id)!, transfer_peer_id: null });
    if (peer) store.set(peer, { ...store.get(peer)!, transfer_peer_id: null });
  });
  unlinkRefund.mockImplementation(async (id: string) => {
    const peer = store.get(id)?.refund_peer_id;
    store.set(id, { ...store.get(id)!, refund_peer_id: null });
    if (peer) store.set(peer, { ...store.get(peer)!, refund_peer_id: null });
  });
});

describe("refund links", () => {
  it("shows the paired booking and opens it", async () => {
    const refund = tx("r1", 500, "Shop Erstattung", "p1");
    const payment = tx("p1", -500, "Shop", "r1");
    store.set("r1", refund);
    store.set("p1", payment);

    show(refund);

    const link = await screen.findByRole("button", { name: /Shop/ });
    expect(getTransaction).toHaveBeenCalledWith("p1");
    fireEvent.click(link);
    expect(await screen.findByRole("button", { name: /Shop Erstattung/ })).toBeTruthy();
  });

  it("links a chosen booking and unlinks it again", async () => {
    const refund = tx("r1", 500, "Shop Erstattung");
    const payment = tx("p1", -500, "Shop");
    store.set("r1", refund);
    store.set("p1", payment);
    for (let i = 1; i <= 9; i++) store.set(`x${i}`, tx(`x${i}`, -600 - i, `Other ${i}`));

    show(refund);

    fireEvent.click(await screen.findByRole("button", { name: "Link refund…" }));
    fireEvent.change(await screen.findByPlaceholderText("Search…"), { target: { value: "Shop" } });
    const options = await screen.findByRole("listbox");
    expect(within(options).queryByText("Other 1")).toBeNull();
    fireEvent.click(within(options).getByRole("button", { name: /Shop/ }));
    expect(linkRefunds).toHaveBeenCalledWith("r1", "p1");
    expect(await screen.findByRole("button", { name: /Shop/ })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Unlink refund" }));
    expect(unlinkRefund).toHaveBeenCalledWith("r1");
    expect(await screen.findByRole("button", { name: "Link refund…" })).toBeTruthy();
  });
});

describe("transfer links", () => {
  it("links an existing booking in another account and unlinks it again", async () => {
    const out = { ...tx("o1", -5000, "Sparen"), account_id: "giro" };
    const back = { ...tx("i1", 5000, "Einzahlung"), account_id: "tagesgeld", account_name: "Tagesgeld" };
    store.set("o1", out);
    store.set("i1", back);

    show(out);

    fireEvent.click(await screen.findByRole("button", { name: "Link existing booking…" }));
    fireEvent.click(within(await screen.findByRole("listbox")).getByRole("button", { name: /Einzahlung/ }));
    expect(linkTransfers).toHaveBeenCalledWith("o1", "i1");

    fireEvent.click(await screen.findByRole("button", { name: "Unlink transfer" }));
    expect(unlinkTransfer).toHaveBeenCalledWith("o1");
    expect(await screen.findByRole("button", { name: "Link existing booking…" })).toBeTruthy();
  });
});

describe("reset", () => {
  it("resets the booking to its import state", async () => {
    const booking = { ...tx("b1", 35000, "Freiwilligendienst Nord e.V."), contract_id: "old", contract_locked: true };
    store.set("b1", booking);
    resetTransaction.mockImplementation(async (id: string) => {
      store.set(id, { ...store.get(id)!, contract_id: "pocket" });
    });

    show(booking);
    fireEvent.click(await screen.findByRole("button", { name: "Reset to import state" }));

    expect(resetTransaction).toHaveBeenCalledWith("b1");
    expect(await screen.findByText("Reset to import state", { selector: "span[data-selectable]" })).toBeTruthy();
  });

  it("hides reset for an unchanged booking", async () => {
    const booking = tx("b2", -1000, "Unchanged Shop");
    store.set("b2", booking);

    show(booking);

    expect(await screen.findByRole("dialog")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Reset to import state" })).toBeNull();
  });
});

describe("imported bookings", () => {
  it("keeps the bank data and saves a new name", async () => {
    const booking = { ...tx("i1", -890, "CAFE KRANICH 0815"), account_id: "giro", name: "Cafe Kranich", imported: true };
    store.set("i1", booking);
    saveTransaction.mockImplementation(async (input) => ({ ...booking, name: input.name, renamed: 2, learned: 0 }));

    show(booking);

    const name = (await screen.findByLabelText("Name")) as HTMLInputElement;
    await screen.findByDisplayValue("Cafe Kranich");
    expect(screen.getByText("CAFE KRANICH 0815")).toBeTruthy();
    expect(screen.queryByLabelText("Recipient")).toBeNull();
    expect(screen.queryByLabelText("Amount")).toBeNull();
    fireEvent.change(name, { target: { value: "Kranich" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByText("Saved. 2 more renamed to Kranich")).toBeTruthy();
    expect(saveTransaction).toHaveBeenCalledWith(expect.objectContaining({ id: "i1", name: "Kranich", amount_cents: -890, counterparty: "CAFE KRANICH 0815" }));
  });
});
