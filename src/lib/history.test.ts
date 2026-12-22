import { describe, expect, it } from "vitest";
import { evaluateBudget } from "./history";

describe("evaluateBudget", () => {
  it("classifies ok, warn, and exceeded levels accurately", () => {
    expect(evaluateBudget(10, 50, 80)?.level).toBe("ok");
    expect(evaluateBudget(40, 50, 80)?.level).toBe("warn");
    expect(evaluateBudget(50, 50, 80)?.level).toBe("exceeded");
    expect(evaluateBudget(65, 50, 80)?.percent).toBeCloseTo(130);
  });

  it("returns null for unset or invalid limits", () => {
    expect(evaluateBudget(10, null, 80)).toBeNull();
    expect(evaluateBudget(10, 0, 80)).toBeNull();
    expect(evaluateBudget(10, -5, 80)).toBeNull();
    expect(evaluateBudget(Number.NaN, 50, 80)).toBeNull();
  });
});
