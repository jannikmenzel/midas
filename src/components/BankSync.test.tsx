import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { act } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BankConnection, SyncStep } from "../lib/api";
import { BankSyncHost, clearNewBookings, newBookings, requestBankSync } from "./BankSync";
import { SyncStatusDock } from "./SyncStatus";
import { ToastProvider } from "./ui";

const mock = vi.hoisted(() => ({
  bankSync: vi.fn(),
  bankSyncTan: vi.fn(),
  bankSyncPoll: vi.fn(),
  bankSyncCancel: vi.fn(async () => {}),
}));

vi.mock("../lib/api", async (original) => {
  const mod = await original<typeof import("../lib/api")>();
  return { ...mod, api: { ...mod.api, ...mock } };
});

const connection: BankConnection = {
  id: "c1",
  kind: "fints",
  name: "Beispielbank",
  blz: "12345678",
  user_id: "kunde",
  last_sync_at: null,
  last_error: null,
  accounts: [],
};

const step = (part: Partial<SyncStep>): SyncStep => ({ run: null, need_pin: false, tan: null, accounts: [], unlinked: [], ...part });

const show = () =>
  render(
    <ToastProvider>
      <BankSyncHost />
      <SyncStatusDock />
    </ToastProvider>,
  );

describe("BankSyncHost", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    clearNewBookings(newBookings());
  });

  it("asks for the PIN, then a typed TAN and shows what came in", async () => {
    mock.bankSync.mockResolvedValueOnce(step({ need_pin: true }));
    mock.bankSync.mockResolvedValueOnce(step({ run: "r1", tan: { challenge: "TAN aus der SMS", decoupled: false, wait_ms: 0, ask_before_poll: false, rejected: null } }));
    mock.bankSyncTan.mockResolvedValueOnce(
      step({
        accounts: [{ account_id: "giro", account_name: "Girokonto", imported: 3, duplicates: 1, other_currency: 0, balance: null, new_ids: ["a", "b", "c"] }],
        unlinked: ["DE02120300000000202051"],
      }),
    );
    show();
    act(() => requestBankSync(connection));

    fireEvent.change(await screen.findByLabelText("Online banking PIN"), { target: { value: "12345" } });
    const remember = screen.getByRole("switch", { name: /Remember PIN on this device/ });
    expect(remember.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(remember);
    fireEvent.click(screen.getByRole("button", { name: "Fetch" }));
    await waitFor(() => expect(mock.bankSync).toHaveBeenLastCalledWith("c1", "12345", true));

    expect(await screen.findByText("TAN aus der SMS")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("TAN"), { target: { value: "987654" } });
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(mock.bankSyncTan).toHaveBeenCalledWith("r1", "987654"));

    expect(await screen.findByText("Beispielbank: 3 new bookings")).toBeTruthy();
    expect(screen.getByText(/Not linked, no account with this IBAN: DE02120300000000202051/)).toBeTruthy();
    expect([...newBookings()]).toEqual(["a", "b", "c"]);
    clearNewBookings(new Set(["a", "b"]));
    expect([...newBookings()]).toEqual(["c"]);
  });

  it("polls by itself while the bank waits for the app approval", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    mock.bankSync.mockResolvedValueOnce(step({ run: "r2", tan: { challenge: "", decoupled: true, wait_ms: 1000, ask_before_poll: false, rejected: null } }));
    mock.bankSyncPoll.mockResolvedValueOnce(step({ accounts: [] }));
    show();
    act(() => requestBankSync(connection));
    expect(await screen.findByText("Approve the access in your banking app.")).toBeTruthy();
    await act(() => vi.advanceTimersByTimeAsync(1100));
    await waitFor(() => expect(mock.bankSyncPoll).toHaveBeenCalledWith("r2"));
    vi.useRealTimers();
  });

  it("keeps the approval dialog open while it asks the bank again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const waiting = { challenge: "Auftrag in der App freigeben", decoupled: true, wait_ms: 1000, ask_before_poll: false, rejected: null };
    let answer: (s: SyncStep) => void = () => {};
    mock.bankSync.mockResolvedValueOnce(step({ run: "r5", tan: waiting }));
    mock.bankSyncPoll.mockImplementationOnce(() => new Promise<SyncStep>((resolve) => (answer = resolve)));
    show();
    act(() => requestBankSync(connection));
    const dialog = await screen.findByRole("dialog");
    await act(() => vi.advanceTimersByTimeAsync(1100));
    await waitFor(() => expect(mock.bankSyncPoll).toHaveBeenCalledWith("r5"));
    expect(screen.getByRole("dialog")).toBe(dialog);
    await act(async () => answer(step({ run: "r5", tan: waiting })));
    expect(screen.getByRole("dialog")).toBe(dialog);
    expect(screen.getByText("Auftrag in der App freigeben")).toBeTruthy();
    vi.useRealTimers();
  });

  it("waits with the poll until the app is in the foreground again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    let visibility = "hidden";
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => visibility });
    mock.bankSync.mockResolvedValueOnce(step({ run: "r7", tan: { challenge: "", decoupled: true, wait_ms: 1000, ask_before_poll: false, rejected: null } }));
    mock.bankSyncPoll.mockResolvedValueOnce(step({ accounts: [] }));
    show();
    act(() => requestBankSync(connection));
    await screen.findByRole("dialog");
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(mock.bankSyncPoll).not.toHaveBeenCalled();
    visibility = "visible";
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await act(() => vi.advanceTimersByTimeAsync(500));
    expect(mock.bankSyncPoll).not.toHaveBeenCalled();
    await act(() => vi.advanceTimersByTimeAsync(1100));
    await waitFor(() => expect(mock.bankSyncPoll).toHaveBeenCalledWith("r7"));
    delete (document as { visibilityState?: string }).visibilityState;
    vi.useRealTimers();
  });

  it("ignores a late answer after the approval was cancelled", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    let answer: (s: SyncStep) => void = () => {};
    mock.bankSync.mockResolvedValueOnce(step({ run: "r6", tan: { challenge: "", decoupled: true, wait_ms: 1000, ask_before_poll: false, rejected: null } }));
    mock.bankSyncPoll.mockImplementationOnce(() => new Promise<SyncStep>((resolve) => (answer = resolve)));
    show();
    act(() => requestBankSync(connection));
    await screen.findByRole("dialog");
    await act(() => vi.advanceTimersByTimeAsync(1100));
    await waitFor(() => expect(mock.bankSyncPoll).toHaveBeenCalledWith("r6"));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => answer(step({ accounts: [{ account_id: "giro", account_name: "Girokonto", imported: 2, duplicates: 0, other_currency: 0, balance: null, new_ids: ["x"] }] })));
    expect(screen.queryByText("Beispielbank: 2 new bookings")).toBeNull();
    expect(mock.bankSyncCancel).toHaveBeenCalledWith("r6");
    vi.useRealTimers();
  });

  it("silently completes a manual fetch with no new bookings", async () => {
    mock.bankSync.mockResolvedValueOnce(
      step({
        accounts: [
          { account_id: "giro", account_name: "ING Girokonto", imported: 0, duplicates: 0, other_currency: 0, balance: null, new_ids: [] },
          { account_id: "extra", account_name: "ING Extrakonto", imported: 0, duplicates: 0, other_currency: 0, balance: null, new_ids: [] },
        ],
      }),
    );
    show();
    act(() => requestBankSync(connection));

    expect(await screen.findByText("Fetching Beispielbank...")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
    expect(screen.queryByText("ING Girokonto: 0 new bookings")).toBeNull();
    expect(screen.queryByText("ING Extrakonto: 0 new bookings")).toBeNull();
  });

  it("skips a connection without PIN when fetching on start", async () => {
    mock.bankSync.mockResolvedValueOnce(step({ need_pin: true }));
    show();
    act(() => requestBankSync(connection, true));
    await waitFor(() => expect(mock.bankSync).toHaveBeenCalledTimes(1));
    expect(screen.queryByLabelText("Online banking PIN")).toBeNull();
  });
});

describe("fetching on start", () => {
  beforeEach(() => vi.clearAllMocks());

  it("waits for the app approval in the background and reports the result", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    mock.bankSync.mockResolvedValueOnce(step({ run: "r3", tan: { challenge: "", decoupled: true, wait_ms: 1000, ask_before_poll: false, rejected: null } }));
    mock.bankSyncPoll.mockResolvedValueOnce(step({ accounts: [{ account_id: "giro", account_name: "Girokonto", imported: 2, duplicates: 0, other_currency: 0, balance: null, new_ids: ["x", "y"] }] }));
    show();
    act(() => requestBankSync(connection, true));
    expect(await screen.findByText("Beispielbank: approve in your banking app")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    await act(() => vi.advanceTimersByTimeAsync(1100));
    expect(await screen.findByText("Beispielbank: 2 new bookings")).toBeTruthy();
    expect(screen.queryByRole("status")).toBeNull();
    vi.useRealTimers();
  });

  it("gives up quietly when a typed TAN is needed", async () => {
    mock.bankSync.mockResolvedValueOnce(step({ run: "r4", tan: { challenge: "TAN", decoupled: false, wait_ms: 0, ask_before_poll: false, rejected: null } }));
    show();
    act(() => requestBankSync(connection, true));
    await waitFor(() => expect(mock.bankSyncCancel).toHaveBeenCalledWith("r4"));
    expect(screen.queryByLabelText("TAN")).toBeNull();
    expect(await screen.findByText(/needs a TAN/)).toBeTruthy();
  });
});
