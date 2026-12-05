import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ToastProvider } from "@mid/ui";
import { type Account } from "../lib/api";
import { AppContext } from "../lib/nav";
import { ImportDialog } from "./ImportDialog";

const mock = vi.hoisted(() => ({
  listCategories: vi.fn(),
  importPreview: vi.fn(),
  csvDraft: vi.fn(),
  csvImport: vi.fn(),
  tradeCsvDraft: vi.fn(),
  tradeCsvImport: vi.fn(),
}));

vi.mock("../lib/api", async (original) => {
  const mod = await original<typeof import("../lib/api")>();
  return { ...mod, api: { ...mod.api, ...mock } };
});

const account = (id: string, name: string, kind: Account["kind"]): Account => ({
  id,
  name,
  kind,
  institution: "Beispielbroker",
  iban: null,
  currency: "EUR",
  opening_balance_cents: 0,
  color: "#a3842c",
  in_net_worth: true,
  archived: false,
  balance_cents: 0,
  transaction_count: 0,
});

const accounts = [account("cash", "Verrechnungskonto", "savings"), account("depot", "Depot", "depot")];
const rows = [["date", "type", "name", "amount"]];
const skip = (row: number, reason: string) => ({ row, reason, text: "2026-03-05 · BUY" });
const result = (imported: number) => ({ imported, duplicates: 0, skipped: 0, contracts: 0, transfers: 0, other_currency: 0, balance: null, to_review: 0, new_ids: [] });

function open() {
  const app = { route: "transactions" as const, params: {}, go: vi.fn(), settings: {} as never, reloadSettings: async () => {}, theme: "system" as const, setTheme: () => {}, openSearch: () => {} };
  render(
    <AppContext.Provider value={app}>
      <ToastProvider>
        <ImportDialog open onClose={() => {}} accounts={accounts} />
      </ToastProvider>
    </AppContext.Provider>,
  );
}

function choose() {
  const input = document.querySelector("input[type=file]") as HTMLInputElement;
  fireEvent.change(input, { target: { files: [new File(["date,type"], "export.csv", { type: "text/csv" })] } });
}

describe("ImportDialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    mock.listCategories.mockResolvedValue([]);
    mock.importPreview.mockResolvedValue({
      rows,
      format: "Beispielbroker",
      bookings: { delimiter: ",", format: "beispiel" },
      orders: { delimiter: ",", decimal: ".", format: "beispiel" },
    });
    mock.csvDraft.mockResolvedValue({
      rows: [{ date: "2026-03-01", amount_cents: 10000, counterparty: "Einzahlung", purpose: null, display_name: null, category_id: null, category_source: null, duplicate: false }],
      skipped: 2,
      skipped_rows: [skip(5, "Kein Betrag"), skip(7, "Kein Datum")],
      other_currency: 0,
      balance: null,
    });
    mock.tradeCsvDraft.mockResolvedValue({
      rows: [{ date: "2026-03-05", kind: "buy", name: "Beispiel AG", new_security: false, quantity: 100000000, price_micros: 75000000, amount_cents: 7500, duplicate: false }],
      skipped: 2,
      skipped_rows: [skip(2, "Keine Order"), skip(7, "Kein Datum")],
    });
    mock.csvImport.mockResolvedValue(result(1));
    mock.tradeCsvImport.mockResolvedValue(result(1));
  });

  it("splits a broker export into bookings and orders", async () => {
    open();
    choose();
    expect(await screen.findByText("Into depot")).toBeTruthy();
    expect(screen.getByText("Recognised as an export from Beispielbroker")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Columns/ })).toBeNull();
    await waitFor(() => expect(mock.tradeCsvDraft).toHaveBeenCalledWith("depot", expect.anything(), expect.anything()));
    fireEvent.click(await screen.findByRole("button", { name: /^Skipped\s*1$/ }));
    expect(screen.getByText("Kein Datum")).toBeTruthy();
    expect(screen.queryByText("Kein Betrag")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await waitFor(() => expect(mock.tradeCsvImport).toHaveBeenCalledWith("depot", expect.anything(), expect.anything()));
    expect(mock.csvImport).toHaveBeenCalledWith("cash", "export.csv", expect.anything(), expect.anything());
  });

  it("stays a plain bank import for a bank file", async () => {
    mock.importPreview.mockResolvedValue({ rows, format: null, bookings: { delimiter: ",", header_row: 0, date_col: 0, amount_col: 3 }, orders: null });
    open();
    choose();
    await waitFor(() => expect(mock.csvDraft).toHaveBeenCalled());
    expect(screen.queryByText("Into depot")).toBeNull();
    expect(screen.getByRole("button", { name: /Columns/ })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await waitFor(() => expect(mock.csvImport).toHaveBeenCalled());
    expect(mock.tradeCsvImport).not.toHaveBeenCalled();
  });
});
