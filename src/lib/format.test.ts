import { describe, expect, test } from "vitest";
import { compactIban, iban } from "./format";

describe("iban", () => {
  test("groups in blocks of four", () => {
    expect(iban("DE89370400440532013000")).toBe("DE89 3704 0044 0532 0130 00");
    expect(iban("de89 37040044 0532013000 ")).toBe("DE89 3704 0044 0532 0130 00");
    expect(iban("DE89")).toBe("DE89");
    expect(iban("DE893")).toBe("DE89 3");
    expect(iban("")).toBe("");
  });

  test("compacts for storage", () => {
    expect(compactIban("de89 3704 0044")).toBe("DE8937040044");
  });
});
