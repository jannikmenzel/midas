import { describe, expect, it } from "vitest";
import type { Point } from "../lib/api";
import { visibleHistory } from "./Wealth";

const point = (date: string, securities_cents: number, invested_cents: number): Point => ({
  date,
  total_cents: 0,
  securities_cents,
  invested_cents,
});

describe("visibleHistory", () => {
  const points = [
    point("2023-07-03", 0, 0),
    point("2024-10-14", 0, 1000),
    point("2024-11-14", 1200, 1000),
  ];

  it("starts the depot chart at the first depot booking", () => {
    expect(visibleHistory(points, "depot").map((p) => p.date)).toEqual(["2024-10-14", "2024-11-14"]);
  });

  it("keeps the net worth chart unchanged", () => {
    expect(visibleHistory(points, "total")).toBe(points);
  });
});
