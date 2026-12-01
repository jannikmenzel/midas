import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { act } from "react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, expect, test, vi } from "vitest";
import App from "./App";
import { ToastProvider } from "./components/ui";
import { categoryOptions } from "./lib/labels";
import type { Category } from "./lib/api";

const data: Record<string, unknown> = {};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => data[cmd]),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const account = {
  id: "giro",
  name: "Girokonto",
  kind: "checking",
  institution: "Testbank",
  iban: null,
  currency: "EUR",
  opening_balance_cents: 0,
  color: "#4f7a8a",
  in_net_worth: true,
  archived: false,
  balance_cents: 123456,
  transaction_count: 0,
};

beforeEach(() => {
  Object.assign(data, {
    get_settings: { language: "en", quotes_enabled: false, quotes_refreshed_at: null },
    pin_enabled: false,
    list_accounts: [],
    net_worth: { total_cents: 0, assets_cents: 0, liabilities_cents: 0, securities_cents: 0, invested_cents: 0, groups: [], accounts: [] },
    net_worth_history: [],
    list_transactions: { items: [], total_count: 0, excluded_count: 0, income_cents: 0, expense_cents: 0 },
    spending_by_category: [],
    cashflow: [],
    contract_overview: { monthly_cost_cents: 0, monthly_income_cents: 0, active_count: 0, upcoming: [] },
    list_contracts: [],
    contract_suggestions: [],
    list_categories: [],
    list_securities: [],
    portfolio: { open: [], closed: [], value_cents: 0, cost_cents: 0, unrealized_cents: 0, realized_cents: 0, dividends_cents: 0, by_kind: [] },
    list_trades: [],
    list_rules: [],
    counterparties: [],
  });
});

const renderApp = () =>
  render(
    <ToastProvider>
      <App />
    </ToastProvider>,
  );

test("welcomes new users without accounts", async () => {
  renderApp();
  expect(await screen.findByRole("heading", { name: "Overview" })).toBeTruthy();
  expect(await screen.findByText("Welcome to Midas")).toBeTruthy();
});

test("updates prices once on start when the price service is on", async () => {
  data.get_settings = { language: "en", quotes_enabled: true, quotes_refreshed_at: null };
  data.refresh_quotes = { updated: 0, failed: [] };
  vi.mocked(invoke).mockClear();
  const refreshes = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "refresh_quotes").length;
  renderApp();
  await waitFor(() => expect(refreshes()).toBe(1));
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(refreshes()).toBe(1);
});

test("leaves prices alone when the price service is off", async () => {
  vi.mocked(invoke).mockClear();
  renderApp();
  expect(await screen.findByRole("heading", { name: "Overview" })).toBeTruthy();
  expect(vi.mocked(invoke).mock.calls.some(([cmd]) => cmd === "refresh_quotes")).toBe(false);
});

test("pulling down on mobile overview fetches linked bank accounts", async () => {
  data.list_accounts = [account];
  data.bank_connections = [
    {
      id: "connection-1",
      kind: "fints",
      name: "Testbank",
      blz: "12345678",
      user_id: "user",
      last_sync_at: null,
      last_error: null,
      accounts: [{ id: "giro", name: "Girokonto" }],
    },
  ];
  data.fints_available = true;
  data.bank_sync = { run: null, need_pin: false, tan: null, accounts: [], unlinked: [] };
  vi.mocked(invoke).mockClear();
  renderApp();
  await screen.findByText("Net worth");
  await screen.findByRole("button", { name: "Sync all accounts" });
  const main = document.querySelector("main")!;
  const dispatchTouch = (type: string, y: number, active: boolean, target: Element = main) => {
    const event = new Event(type, { bubbles: true, cancelable: true });
    const touch = { identifier: 1, target, clientX: 20, clientY: y };
    Object.defineProperty(event, "touches", { value: active ? [touch] : [] });
    Object.defineProperty(event, "changedTouches", { value: [touch] });
    target.dispatchEvent(event);
  };
  const syncs = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "bank_sync").length;
  act(() => {
    dispatchTouch("touchstart", 100, true);
    dispatchTouch("touchmove", 180, true);
  });
  expect(screen.getByRole("status").textContent).toBe("Release to sync accounts");
  act(() => dispatchTouch("touchend", 180, false));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("bank_sync", { id: "connection-1", pin: null, remember: false }));
  await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  const button = screen.getByRole("button", { name: "Sync all accounts" });
  act(() => {
    dispatchTouch("touchstart", 100, true, button);
    dispatchTouch("touchend", 100, false, button);
  });
  await act(async () => {});
  expect(syncs()).toBe(1);
});

test("asks for the PIN before showing anything", async () => {
  data.pin_enabled = true;
  data.biometrics_status = { available: false, enabled: false };
  data.list_accounts = [account];
  renderApp();
  expect(await screen.findByRole("heading", { name: "Midas is locked" })).toBeTruthy();
  expect(screen.queryByText("Net worth")).toBeNull();
  data.unlock = true;
  fireEvent.change(screen.getByLabelText("PIN"), { target: { value: "04711" } });
  expect(await screen.findByText("Net worth")).toBeTruthy();
});

test("shows accounts and navigates between sections", async () => {
  data.list_accounts = [account];
  renderApp();
  expect(await screen.findByText("Net worth")).toBeTruthy();
  expect(screen.queryByText("Welcome to Midas")).toBeNull();
  const nav = screen.getAllByRole("navigation", { name: "Main navigation" })[0];
  fireEvent.click(within(nav).getByRole("button", { name: /Contracts/ }));
  expect(await screen.findByRole("heading", { name: "Contracts" })).toBeTruthy();
  fireEvent.click(within(nav).getByRole("button", { name: /Wealth/ }));
  expect(await screen.findByRole("heading", { name: "Wealth" })).toBeTruthy();
  expect(await screen.findByText("No depot yet")).toBeTruthy();
});

test("category options show the parent path", () => {
  const cats: Category[] = [
    { id: "housing", parent_id: null, name: "Housing", kind: "expense", color: "#111", builtin: true, transaction_count: 0 },
    { id: "rent", parent_id: "housing", name: "Rent", kind: "expense", color: "#111", builtin: true, transaction_count: 0 },
    { id: "salary", parent_id: null, name: "Salary", kind: "income", color: "#222", builtin: true, transaction_count: 0 },
  ];
  expect(categoryOptions(cats, ["expense"], "None").map((o) => o.label)).toEqual(["None", "Housing", "Housing › Rent"]);
});

test("command palette opens with the shortcut and runs actions", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Overview" });
  fireEvent.keyDown(window, { key: "k", metaKey: true });
  const dialog = await screen.findByRole("dialog", { name: "Search" });
  fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "contr" } });
  fireEvent.click(within(dialog).getByRole("option", { name: "Contracts" }));
  expect(await screen.findByRole("heading", { name: "Contracts" })).toBeTruthy();
});

test("command palette finds accounts", async () => {
  data.list_accounts = [account];
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: /Search or run an action/ }));
  const dialog = await screen.findByRole("dialog", { name: "Search" });
  fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "giro" } });
  expect(await within(dialog).findByRole("option", { name: /Girokonto/ })).toBeTruthy();
});

test("contract price changes can be dismissed and payments opened, added and unlinked", async () => {
  const contract = {
    id: "phone", name: "Phone", category_id: null, category_name: null, category_color: null, category_builtin: false,
    account_id: "giro", account_name: "Girokonto", amount_cents: -1999, currency: "EUR", frequency: "monthly", interval_days: null,
    first_due: "2026-01-05", start_date: null, min_term_months: null, renewal_months: null, notice_value: null, notice_unit: null,
    status: "active", end_date: null, contract_number: null, customer_number: null, match_counterparty: null, note: null,
    next_due: "2026-12-05", monthly_cents: -1999, ends_on: null, cancel_by: null, payment_count: 1, last_payment: "2026-11-05", price_change_cents: null,
  };
  const payment = {
    id: "tx1", account_id: "giro", account_name: "Girokonto", account_color: "#4f7a8a", date: "2026-11-05", value_date: null,
    amount_cents: -1999, currency: "EUR", counterparty: "Telekom Deutschland", counterparty_iban: null, purpose: null, note: null,
    category_id: null, category_name: null, category_color: null, category_builtin: false, category_kind: null,
    contract_id: "phone", contract_name: "Phone", transfer_peer_id: null, transfer_account_id: null, status: "booked",
  };
  data.list_accounts = [account];
  data.list_contracts = [{ ...contract, price_change_cents: -100 }];
  data.list_transactions = { items: [payment], total_count: 1, excluded_count: 0, income_cents: 0, expense_cents: 1999 };
  renderApp();
  const nav = (await screen.findAllByRole("navigation", { name: "Main navigation" }))[0];
  fireEvent.click(within(nav).getByRole("button", { name: /Contracts/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Dismiss" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("dismiss_price_change", { id: "phone" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Phone" }));
  const sheet = await screen.findByRole("dialog", { name: "" });
  expect(await within(sheet).findByText("Telekom Deutschland")).toBeTruthy();

  fireEvent.click(within(sheet).getByRole("button", { name: "Remove from contract" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("bulk_edit", { edit: { ids: ["tx1"], set_contract: true, contract_id: null } }));

  fireEvent.click(within(sheet).getByRole("button", { name: "Add" }));
  const dialogs = await screen.findAllByRole("dialog");
  const txSheet = dialogs[dialogs.length - 1];
  expect(await within(txSheet).findByDisplayValue(/19[.,]99/)).toBeTruthy();
});

test("opens statistics from the overview and averages completed months", async () => {
  const month = (offset: number) => {
    const d = new Date();
    const m = new Date(d.getFullYear(), d.getMonth() + offset, 1);
    return `${m.getFullYear()}-${String(m.getMonth() + 1).padStart(2, "0")}`;
  };
  data.list_accounts = [account];
  data.cashflow = [
    { month: month(-2), income_cents: 300000, expense_cents: 200000 },
    { month: month(-1), income_cents: 300000, expense_cents: 280000 },
    { month: month(0), income_cents: 999900, expense_cents: 999900 },
  ];
  data.category_flow = [
    { month: month(-1), id: "food", name: "Food", color: "#c27c3a", builtin: false, income_cents: 0, expense_cents: 48000 },
    { month: month(-1), id: "salary", name: "Salary", color: "#2b7c64", builtin: false, income_cents: 300000, expense_cents: 0 },
  ];
  data.top_counterparties = [{ name: "Rewe", income_cents: 0, expense_cents: 48000, count: 6 }];
  renderApp();
  const chart = await screen.findByRole("region", { name: "Income and spending" });
  fireEvent.click(await within(chart).findByRole("button", { name: /Statistics/ }));
  expect(await screen.findByRole("heading", { name: "Statistics" })).toBeTruthy();
  expect(await screen.findByText("€2,400.00")).toBeTruthy();
  expect(screen.getByText("20 %")).toBeTruthy();
  expect(await screen.findByText("€240.00")).toBeTruthy();
  expect(await screen.findByText("Rewe")).toBeTruthy();
  const tabs = screen.getAllByRole("navigation", { name: "Main navigation" })[1];
  expect(within(tabs).getByRole("button", { name: /Overview/ }).getAttribute("aria-current")).toBe("page");
  fireEvent.click(screen.getByRole("button", { name: /Food/ }));
  await waitFor(() =>
    expect(vi.mocked(invoke)).toHaveBeenCalledWith(
      "list_transactions",
      expect.objectContaining({ filter: expect.objectContaining({ from: `${month(-2)}-01`, category_ids: ["food"], kinds: ["out"] }) }),
    ),
  );
});

test("updates prices only after the first sync", async () => {
  data.get_settings = { language: "en", quotes_enabled: true, quotes_refreshed_at: null };
  data.refresh_quotes = { updated: 0, failed: [] };
  data.sync_settings = { url: "https://example.com/dav", user: "demo", has_password: true, configured: true, synced_at: null };
  data.sync_now = { outcome: "up_to_date", info: data.sync_settings };
  vi.mocked(invoke).mockClear();
  const done: string[] = [];
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === "sync_now") await new Promise((resolve) => setTimeout(resolve, 100));
    done.push(cmd);
    return data[cmd];
  });
  renderApp();
  const order = () => done;
  await waitFor(() => expect(order()).toContain("refresh_quotes"));
  expect(order().indexOf("sync_now")).toBeGreaterThanOrEqual(0);
  expect(order().indexOf("sync_now")).toBeLessThan(order().indexOf("refresh_quotes"));
});
