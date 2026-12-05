import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ToastProvider } from "@mid/ui";
import { ReviewDeck } from "./ReviewDeck";
import { type Category, type ReviewCard, type ReviewDecision } from "../lib/api";

const mock = vi.hoisted(() => ({
  decisions: [] as ReviewDecision[],
  cards: [] as ReviewCard[],
  gate: null as null | ((d: ReviewDecision) => Promise<number>),
}));

vi.mock("../lib/api", async (original) => ({
  ...(await original<typeof import("../lib/api")>()),
  api: {
    reviewQueue: () => Promise.resolve(mock.cards),
    reviewDecide: (d: ReviewDecision) => {
      mock.decisions.push(d);
      return mock.gate ? mock.gate(d) : Promise.resolve(d.ids.length);
    },
  },
}));

const category = (id: string, name: string, kind: Category["kind"] = "expense"): Category =>
  ({ id, name, kind, color: "#888888", builtin: false, parent_id: null, transaction_count: 0 }) as Category;

const categories = [
  category("dining", "Essen"),
  category("hobbies", "Hobby"),
  category("car", "Auto"),
  category("salary", "Gehalt", "income"),
];

const card = (name: string, suggestions: string[]): ReviewCard => ({
  key: name.toLowerCase(),
  name,
  pattern: name.toUpperCase(),
  direction: "out",
  count: 2,
  total_cents: -970,
  avg_cents: -485,
  category_id: null,
  suggestions,
  samples: [{ date: "2026-03-01", amount_cents: -450, counterparty: name.toUpperCase(), purpose: null }],
  ids: [`${name}-1`, `${name}-2`],
});

const open = () =>
  render(
    <ToastProvider>
      <ReviewDeck open onClose={() => {}} categories={categories} />
    </ToastProvider>,
  );

describe("ReviewDeck", () => {
  beforeEach(() => {
    mock.decisions = [];
    mock.gate = null;
    mock.cards = [card("Kiosk Sonne", ["dining", "hobbies"]), card("Werkstatt Nord", ["car"])];
  });

  it("applies the chosen category and a new name for every booking of the card", async () => {
    open();
    expect(await screen.findByDisplayValue("Kiosk Sonne")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Sonnenkiosk" } });
    fireEvent.click(screen.getByRole("button", { name: /Hobby/ }));
    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    await screen.findByDisplayValue("Werkstatt Nord");
    expect(mock.decisions).toEqual([
      { name: "KIOSK SONNE", direction: "out", new_name: "Sonnenkiosk", category_id: "hobbies", ids: ["Kiosk Sonne-1", "Kiosk Sonne-2"] },
    ]);
  });

  it("skips with later, goes back with undo and decides by keyboard", async () => {
    open();
    await screen.findByDisplayValue("Kiosk Sonne");
    fireEvent.click(screen.getByRole("button", { name: "Later" }));
    await screen.findByDisplayValue("Werkstatt Nord");
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    await screen.findByDisplayValue("Kiosk Sonne");
    fireEvent.keyDown(window, { key: "2" });
    fireEvent.keyDown(window, { key: "ArrowRight" });
    await waitFor(() => expect(mock.decisions).toHaveLength(1));
    expect(mock.decisions[0].category_id).toBe("hobbies");
    expect(mock.decisions[0].new_name).toBeNull();
  });

  it("swipes right to apply and left to skip", async () => {
    window.matchMedia = ((query: string) => ({ matches: query.includes("hover: none"), media: query })) as unknown as typeof window.matchMedia;
    open();
    await screen.findByDisplayValue("Kiosk Sonne");
    const card = screen.getByDisplayValue("Kiosk Sonne").closest(".rounded-xl")!;
    fireEvent.pointerDown(card, { clientX: 100, clientY: 100 });
    fireEvent.pointerMove(card, { clientX: 140, clientY: 100 });
    expect((card as HTMLElement).style.transform).toBe("translateX(40px)");
    expect(Number((card as HTMLElement).style.opacity)).toBeLessThan(1);
    fireEvent.pointerMove(card, { clientX: 300, clientY: 100 });
    expect((card as HTMLElement).style.transform).toBe("translateX(200px)");
    expect(Number((card as HTMLElement).style.opacity)).toBeGreaterThanOrEqual(0.4);
    fireEvent.pointerMove(card, { clientX: 900, clientY: 100 });
    expect(Number((card as HTMLElement).style.opacity)).toBe(0.4);
    fireEvent.pointerUp(card, { clientX: 220, clientY: 100 });
    await waitFor(() => expect(mock.decisions).toHaveLength(1));
    await screen.findByDisplayValue("Werkstatt Nord");
    const next = screen.getByDisplayValue("Werkstatt Nord").closest(".rounded-xl")!;
    fireEvent.pointerDown(next, { clientX: 220, clientY: 100 });
    fireEvent.pointerUp(next, { clientX: 100, clientY: 100 });
    expect(await screen.findByText("All reviewed")).toBeTruthy();
  });

  it("does not swipe with a mouse", async () => {
    open();
    const card = (await screen.findByDisplayValue("Kiosk Sonne")).closest(".rounded-xl")! as HTMLElement;
    fireEvent.pointerDown(card, { clientX: 100, clientY: 100 });
    fireEvent.pointerMove(card, { clientX: 300, clientY: 100 });
    expect(card.style.transform).toBe("translateX(0px)");
    fireEvent.pointerUp(card, { clientX: 300, clientY: 100 });
    expect(mock.decisions).toHaveLength(0);
  });

  it("ignores Enter on buttons so a card is never decided twice", async () => {
    open();
    await screen.findByDisplayValue("Kiosk Sonne");
    const later = screen.getByRole("button", { name: "Later" });
    fireEvent.keyDown(later, { key: "Enter" });
    expect(mock.decisions).toHaveLength(0);
  });

  it("keeps the card in place while an apply is in flight", async () => {
    let release!: () => void;
    mock.gate = () => new Promise((resolve) => { release = () => resolve(1); });
    open();
    await screen.findByDisplayValue("Kiosk Sonne");
    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    fireEvent.click(screen.getByRole("button", { name: "Later" }));
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(screen.getByDisplayValue("Kiosk Sonne")).toBeTruthy();
    expect(mock.decisions).toHaveLength(1);
    release();
    await screen.findByDisplayValue("Werkstatt Nord");
    mock.gate = null;
  });

  it("does not preselect a category of the wrong kind", async () => {
    mock.cards = [{ ...card("Kiosk Sonne", ["salary"]), category_id: "salary" }];
    open();
    await screen.findByDisplayValue("Kiosk Sonne");
    expect((screen.getByRole("button", { name: "Apply" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("does not decide a card while the category picker is open", async () => {
    open();
    await screen.findByDisplayValue("Kiosk Sonne");
    const trigger = screen.getByRole("button", { name: "Other category…" });
    fireEvent.click(trigger);
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    fireEvent.keyDown(window, { key: "ArrowRight" });
    expect(mock.decisions).toHaveLength(0);
  });
});
