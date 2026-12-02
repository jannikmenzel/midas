import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, WealthfolioInfo } from "../lib/api";
import { SyncStatusDock } from "./SyncStatus";
import { runWealthfolioSync, useWealthfolioAutoSync, WealthfolioCard, WealthfolioSource } from "./Wealthfolio";
import { ToastProvider } from "./ui";

const mock = vi.hoisted(() => ({
  wealthfolioInfo: vi.fn(),
  saveWealthfolio: vi.fn(),
  wealthfolioAccounts: vi.fn(),
  linkWealthfolio: vi.fn(),
  wealthfolioSync: vi.fn(),
  listAccounts: vi.fn(),
  saveAccount: vi.fn(),
}));

vi.mock("../lib/api", async (original) => {
  const mod = await original<typeof import("../lib/api")>();
  return { ...mod, api: { ...mod.api, ...mock } };
});

const empty: WealthfolioInfo = { url: "", has_key: false, synced_at: null, error: null, links: {}, names: {}, blocked: [], history_missing: false };
const connected: WealthfolioInfo = { ...empty, url: "https://wf.example.com", has_key: true };

const account = (id: string, name: string, kind: Account["kind"]): Account => ({
  id,
  name,
  kind,
  institution: null,
  iban: null,
  currency: "EUR",
  opening_balance_cents: 0,
  color: "#a3842c",
  in_net_worth: true,
  archived: false,
  balance_cents: 0,
  transaction_count: 0,
});

const card = () =>
  render(
    <ToastProvider>
      <WealthfolioCard />
    </ToastProvider>,
  );

describe("Wealthfolio", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mock.listAccounts.mockResolvedValue([account("depot", "Depot", "depot"), account("giro", "Girokonto", "checking")]);
    mock.wealthfolioAccounts.mockResolvedValue([
      { id: "wf-depot", name: "Brokerage", kind: "SECURITIES", currency: "EUR", group: "Beispielbroker" },
      { id: "wf-cash", name: "Tagesgeld", kind: "CASH", currency: "EUR", group: null },
    ]);
    mock.wealthfolioSync.mockResolvedValue({ accounts: [] });
  });

  it("connects with address and API key", async () => {
    mock.wealthfolioInfo.mockResolvedValue(empty);
    mock.saveWealthfolio.mockResolvedValue(connected);
    card();
    const address = await screen.findByPlaceholderText("https://wealthfolio.example.com");
    await act(async () => {});
    fireEvent.change(address, { target: { value: "https://wf.example.com/" } });
    fireEvent.change(screen.getByPlaceholderText("Needs accounts:read, activities:read and holdings:read"), { target: { value: "wfp_test" } });
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(mock.saveWealthfolio).toHaveBeenCalledWith("https://wf.example.com/", "wfp_test"));
    expect(await screen.findByText("Brokerage · Beispielbroker")).toBeTruthy();
    expect(screen.getByText("Tagesgeld")).toBeTruthy();
  });

  it("creates a new account for a Wealthfolio account and fetches it", async () => {
    mock.wealthfolioInfo.mockResolvedValue(connected);
    mock.saveAccount.mockResolvedValue("new-depot");
    mock.linkWealthfolio.mockResolvedValue({ ...connected, links: { "wf-depot": "new-depot" } });
    card();
    fireEvent.click(await screen.findByRole("button", { name: "Brokerage" }));
    fireEvent.click(await screen.findByRole("button", { name: "Create new account" }));
    await waitFor(() => expect(mock.saveAccount).toHaveBeenCalledWith(expect.objectContaining({ name: "Brokerage", kind: "depot", institution: "Beispielbroker" })));
    await waitFor(() => expect(mock.linkWealthfolio).toHaveBeenCalledWith("wf-depot", "Brokerage", "new-depot"));
    await waitFor(() => expect(mock.wealthfolioSync).toHaveBeenCalled());
  });

  it("leaves out accounts that already come from bank sync", async () => {
    mock.wealthfolioInfo.mockResolvedValue({ ...connected, blocked: ["giro"] });
    card();
    fireEvent.click(await screen.findByRole("button", { name: "Tagesgeld" }));
    expect(await screen.findByRole("button", { name: "Create new account" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Girokonto" })).toBeNull();
  });

  it("shows the source in a linked account and the bank link otherwise", async () => {
    mock.wealthfolioInfo.mockResolvedValue({ ...connected, links: { "wf-depot": "giro", "wf-bonds": "giro" }, names: { "wf-depot": "Brokerage", "wf-bonds": "Anleihen" } });
    const { rerender } = render(<WealthfolioSource accountId="giro" otherwise={<span>Bankabruf</span>} />);
    expect(await screen.findByText("Wealthfolio · Anleihen, Brokerage")).toBeTruthy();
    expect(screen.queryByText("Bankabruf")).toBeNull();
    rerender(<WealthfolioSource accountId="other" otherwise={<span>Bankabruf</span>} />);
    expect(await screen.findByText("Bankabruf")).toBeTruthy();
  });

  it("shows bottom left while Wealthfolio is fetched", async () => {
    let finish: (value: { accounts: [] }) => void = () => {};
    mock.wealthfolioSync.mockReturnValue(new Promise((resolve) => (finish = resolve)));
    render(<SyncStatusDock />);
    let done: Promise<unknown> = Promise.resolve();
    act(() => {
      done = runWealthfolioSync();
    });
    expect((await screen.findByRole("status")).textContent).toBe("Fetching Wealthfolio...");
    await act(async () => {
      finish({ accounts: [] });
      await done;
    });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("fetches on start only once a day", async () => {
    const Start = () => {
      useWealthfolioAutoSync(true);
      return null;
    };
    const start = () =>
      render(
        <ToastProvider>
          <Start />
        </ToastProvider>,
      );
    mock.wealthfolioInfo.mockResolvedValue({ ...connected, links: { "wf-depot": "depot" }, synced_at: new Date().toISOString() });
    start();
    await waitFor(() => expect(mock.wealthfolioInfo).toHaveBeenCalled());
    await act(async () => {});
    expect(mock.wealthfolioSync).not.toHaveBeenCalled();
    mock.wealthfolioInfo.mockResolvedValue({ ...connected, links: { "wf-depot": "depot" }, synced_at: "2026-01-01T08:00:00Z" });
    start();
    await waitFor(() => expect(mock.wealthfolioSync).toHaveBeenCalledTimes(1));
  });
});
