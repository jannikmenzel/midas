import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, expect, test, vi } from "vitest";
import App from "../App";
import { ToastProvider } from "../components/ui";

const data: Record<string, unknown> = {};
const calls = (cmd: string) =>
  vi
    .mocked(invoke)
    .mock.calls.filter(([name]) => name === cmd)
    .map(([, args]) => args as Record<string, unknown>);
const lastSettings = () => calls("save_settings").slice(-1)[0];

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "save_settings") {
      if (data.fail_onboarded && (args as { settings: { onboarded: boolean } }).settings.onboarded) throw "Disk full";
      data.get_settings = (args as { settings: unknown }).settings;
      return data.get_settings;
    }
    if (cmd === "save_account") {
      const input = (args as { input: Record<string, unknown> }).input;
      if (data.fail_kind === input.kind) throw "Disk full";
      const list = data.list_accounts as { id: string }[];
      const id = (input.id as string | null) ?? `acc-${list.length + 1}`;
      data.list_accounts = [...list.filter((a) => a.id !== id), { ...input, id, balance_cents: 0, transaction_count: 0 }];
      return id;
    }
    if (cmd === "save_valuation") {
      if (data.fail_valuation) throw "Disk full";
      return "val-1";
    }
    return data[cmd];
  }),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

beforeEach(() => {
  vi.mocked(invoke).mockClear();
  for (const key of Object.keys(data)) delete data[key];
  Object.assign(data, {
    get_settings: { language: "en", quotes_enabled: false, quotes_refreshed_at: null, check_updates: true, onboarded: false },
    pin_enabled: false,
    fints_available: false,
    bank_connections: [],
    list_accounts: [],
    wealthfolio_info: { url: "", has_key: false, synced_at: null, error: null, links: {}, names: {}, blocked: [], history_missing: false },
    net_worth: { total_cents: 0, assets_cents: 0, liabilities_cents: 0, securities_cents: 0, invested_cents: 0, groups: [], accounts: [] },
    net_worth_history: [],
    list_transactions: { items: [], total_count: 0, excluded_count: 0, income_cents: 0, expense_cents: 0 },
    spending_by_category: [],
    cashflow: [],
    contract_overview: { monthly_cost_cents: 0, monthly_income_cents: 0, active_count: 0, upcoming: [] },
    list_contracts: [],
    contract_suggestions: [],
    list_categories: [],
  });
});

const renderApp = () =>
  render(
    <ToastProvider>
      <App />
    </ToastProvider>,
  );

const footer = () => within(document.querySelector("footer") as HTMLElement);

test("new users can put the setup off", async () => {
  renderApp();
  expect(await screen.findByRole("heading", { name: "Welcome to Midas" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Set up later" }));
  expect(await screen.findByRole("heading", { name: "Overview" })).toBeTruthy();
  expect(lastSettings()).toEqual({ settings: expect.objectContaining({ onboarded: true }) });
});

test("creates the picked accounts and finishes with a summary", async () => {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  expect(await screen.findByRole("heading", { name: "What do you have?" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Checking account" }));
  fireEvent.click(screen.getByRole("button", { name: "Real estate" }));
  fireEvent.click(footer().getByRole("button", { name: "Continue with 2" }));

  expect(await screen.findByRole("heading", { name: "Your accounts" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Value"), { target: { value: "250000" } });
  fireEvent.click(footer().getByRole("button", { name: "Create 2 accounts" }));

  expect(await screen.findByRole("heading", { name: "Connect depots and savings" })).toBeTruthy();
  expect(calls("save_account").map((c) => (c.input as { kind: string }).kind)).toEqual(["checking", "property"]);
  expect(calls("save_valuation")[0]).toEqual({ input: expect.objectContaining({ account_id: "acc-2", value_cents: 25000000 }) });

  fireEvent.click(footer().getByRole("button", { name: "Skip" }));
  expect(await screen.findByRole("heading", { name: "A few settings" })).toBeTruthy();
  fireEvent.click(screen.getByRole("switch", { name: /Fetch prices from Yahoo Finance/ }));
  await waitFor(() => expect(lastSettings()).toEqual({ settings: expect.objectContaining({ quotes_enabled: true }) }));
  fireEvent.click(footer().getByRole("button", { name: "Continue" }));

  expect(await screen.findByRole("heading", { name: "Ready to go" })).toBeTruthy();
  expect(await screen.findByText("Net worth", undefined, { timeout: 4000 })).toBeTruthy();
  expect(lastSettings()).toEqual({ settings: expect.objectContaining({ onboarded: true, quotes_enabled: true }) });
});

test("going back keeps created accounts instead of adding them again", async () => {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await screen.findByRole("button", { name: "Cash" }));
  fireEvent.click(footer().getByRole("button", { name: "Continue with 1" }));
  fireEvent.click(await footer().findByRole("button", { name: "Create 1 account" }));
  await screen.findByRole("heading", { name: "Connect depots and savings" });
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  fireEvent.click(await footer().findByRole("button", { name: "Continue" }));
  await screen.findByRole("heading", { name: "Connect depots and savings" });
  expect(calls("save_account").map((c) => (c.input as { id: string | null }).id)).toEqual([null, "acc-1"]);
  expect(data.list_accounts).toHaveLength(1);
});

test("a recognised bank fills the provider without dropping what was typed meanwhile", async () => {
  data.fints_banks = [{ blz: "37040044", name: "Testbank" }];
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await screen.findByRole("button", { name: "Checking account" }));
  fireEvent.click(footer().getByRole("button", { name: "Continue with 1" }));
  fireEvent.change(await screen.findByLabelText("IBAN"), { target: { value: "DE89370400440532013000" } });
  fireEvent.change(screen.getByLabelText("Opening balance"), { target: { value: "120" } });
  await waitFor(() => expect((screen.getByLabelText("Bank or provider") as HTMLInputElement).value).toBe("Testbank"));
  expect((screen.getByLabelText("Opening balance") as HTMLInputElement).value).toBe("120");
});

test("a failed save does not create the accounts that were already stored twice", async () => {
  data.fail_kind = "cash";
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await screen.findByRole("button", { name: "Checking account" }));
  fireEvent.click(screen.getByRole("button", { name: "Cash" }));
  fireEvent.click(footer().getByRole("button", { name: "Continue with 2" }));
  fireEvent.click(await footer().findByRole("button", { name: "Create 2 accounts" }));
  await screen.findByText("Disk full");
  delete data.fail_kind;
  fireEvent.click(await footer().findByRole("button", { name: "Create 1 account" }));
  await screen.findByRole("heading", { name: "Connect depots and savings" });
  expect(data.list_accounts).toHaveLength(2);
});

test("an account whose value could not be stored is not created again", async () => {
  data.fail_valuation = true;
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await screen.findByRole("button", { name: "Real estate" }));
  fireEvent.click(footer().getByRole("button", { name: "Continue with 1" }));
  fireEvent.change(await screen.findByLabelText("Value"), { target: { value: "250000" } });
  fireEvent.click(footer().getByRole("button", { name: "Create 1 account" }));
  await screen.findByText("Disk full");
  data.fail_valuation = false;
  fireEvent.click(await footer().findByRole("button", { name: "Continue" }));
  await screen.findByRole("heading", { name: "Connect depots and savings" });
  expect(data.list_accounts).toHaveLength(1);
  expect(calls("save_valuation").slice(-1)[0]).toEqual({ input: expect.objectContaining({ account_id: "acc-1", value_cents: 25000000 }) });
});

test("settings changed in quick succession are all kept", async () => {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await footer().findByRole("button", { name: "Skip" }));
  fireEvent.click(await footer().findByRole("button", { name: "Skip" }));
  await screen.findByRole("heading", { name: "A few settings" });
  fireEvent.click(screen.getByRole("switch", { name: /Fetch prices from Yahoo Finance/ }));
  fireEvent.click(screen.getByRole("switch", { name: /updates/i }));
  await waitFor(() => expect(data.get_settings).toEqual(expect.objectContaining({ quotes_enabled: true, check_updates: false })));
});

test("picks the theme from the previews", async () => {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await footer().findByRole("button", { name: "Skip" }));
  fireEvent.click(await footer().findByRole("button", { name: "Skip" }));
  const dark = await screen.findByRole("button", { name: "Dark" });
  fireEvent.click(dark);
  expect(dark.getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button", { name: "Match system" }).getAttribute("aria-pressed")).toBe("false");
});

test("goes back to the last step when finishing fails", async () => {
  data.fail_onboarded = true;
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Let's go" }));
  fireEvent.click(await footer().findByRole("button", { name: "Skip" }));
  fireEvent.click(await footer().findByRole("button", { name: "Skip" }));
  fireEvent.click(await footer().findByRole("button", { name: "Continue" }));
  expect(await screen.findByRole("heading", { name: "Ready to go" })).toBeTruthy();
  expect(await screen.findByRole("heading", { name: "A few settings" }, { timeout: 4000 })).toBeTruthy();
  expect(screen.getByText("Disk full")).toBeTruthy();
});
