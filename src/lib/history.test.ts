import { expect, test, vi } from "vitest";
import { closeOverlay, openOverlay, startHistory } from "./history";

const popped = () => new Promise<void>((resolve) => window.addEventListener("popstate", () => setTimeout(resolve), { once: true }));

test("an overlay reopened while the last one is still going back keeps one history entry", async () => {
  const onRoute = vi.fn();
  const stop = startHistory(onRoute);
  window.history.pushState({ route: "transactions", params: {}, depth: 1 }, "");
  const close = vi.fn();
  const first = openOverlay(() => {});
  const settled = popped();
  closeOverlay(first);
  openOverlay(close);
  await settled;
  expect(window.history.state).toMatchObject({ route: "transactions", overlay: expect.any(Number) });

  const back = popped();
  window.history.back();
  await back;
  expect(close).toHaveBeenCalledOnce();
  expect(window.history.state).toEqual({ route: "transactions", params: {}, depth: 1 });
  expect(onRoute).not.toHaveBeenCalled();
  stop();
});
