import { describe, expect, it } from "vitest";
import { smoothPath } from "./chart";

const x = (i: number) => i * 10;
const y = (v: number) => 100 - v;

describe("smoothPath", () => {
  it("draws nothing without values", () => {
    expect(smoothPath([], x, y)).toBe("");
  });

  it("joins two values with a straight line and skips gaps", () => {
    expect(smoothPath([1, null, 3], x, y)).toBe("M0,99 L20,97");
  });

  it("curves through every value from three values on", () => {
    const d = smoothPath([1, 5, 2, 8], x, y);
    expect(d.startsWith("M0,99")).toBe(true);
    expect(d.match(/C/g)).toHaveLength(3);
    expect(d.endsWith("30,92")).toBe(true);
  });
});
