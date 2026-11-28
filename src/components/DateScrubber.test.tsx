import { act, fireEvent, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DateScrubber, monthsBetween } from "./DateScrubber";

describe("monthsBetween", () => {
  it("lists every month from newest to oldest across years", () => {
    expect(monthsBetween("2025-02", "2024-11-25")).toEqual(["2025-02", "2025-01", "2024-12", "2024-11"]);
    expect(monthsBetween("2024-11", "2024-11-01")).toEqual(["2024-11"]);
  });
});

describe("DateScrubber", () => {
  it("shows while scrolling and jumps to the month it is dragged to", () => {
    vi.useFakeTimers();
    const container = document.createElement("div");
    document.body.append(container);
    const onJump = vi.fn();
    const { container: view } = render(<DateScrubber container={container} months={["2026-11", "2026-10", "2026-09"]} onJump={onJump} />);
    const track = view.firstElementChild as HTMLElement;
    expect(track.className).toContain("opacity-0");
    act(() => {
      container.dispatchEvent(new Event("scroll"));
    });
    expect(track.className).toContain("opacity-100");
    const thumb = track.firstElementChild as HTMLElement;
    thumb.setPointerCapture = () => {};
    vi.spyOn(track, "getBoundingClientRect").mockReturnValue({ top: 0, height: 300, bottom: 300, left: 0, right: 40, width: 40, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.pointerDown(thumb, { clientY: 290, pointerId: 1 });
    expect(thumb.textContent).toMatch(/2026/);
    fireEvent.pointerUp(thumb, { pointerId: 1 });
    expect(onJump).toHaveBeenCalledWith("2026-09");
    act(() => {
      vi.advanceTimersByTime(1500);
    });
    expect(track.className).toContain("opacity-0");
    vi.useRealTimers();
  });
});
