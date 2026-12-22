import { describe, expect, it } from "vitest";
import { cellTone, formatCost, formatDate, formatDuration, leader, percent, type ContenderSummary } from "./evals";

const summary = (contender: number, score: number, avg_duration_ms: number, runs = 3): ContenderSummary => ({
  contender,
  passed: Math.round(score * runs),
  runs,
  score,
  tasks: [],
  avg_duration_ms,
  cost_usd: null,
});

describe("evals helpers", () => {
  it("ordnet Tabellentöne korrekt zu", () => {
    expect(cellTone(undefined)).toBe("pending");
    expect(cellTone({ task: "plan", passed: 0, runs: 0, pass_at_k: false, pass_all: false })).toBe("pending");
    expect(cellTone({ task: "plan", passed: 3, runs: 3, pass_at_k: true, pass_all: true })).toBe("healthy");
    expect(cellTone({ task: "plan", passed: 1, runs: 3, pass_at_k: true, pass_all: false })).toBe("needs-setup");
    expect(cellTone({ task: "plan", passed: 0, runs: 3, pass_at_k: false, pass_all: false })).toBe("errors");
  });

  it("formatiert Prozent, Dauer, Kosten und Datum", () => {
    expect(percent(0.666)).toBe("67 %");
    expect(formatDuration(12_000)).toBe("12 s");
    expect(formatDuration(65_000)).toBe("1 min 05 s");
    expect(formatCost(null)).toBe("–");
    expect(formatCost(1.5)).toContain("1");
    expect(formatDate("not-a-date")).toBe("not-a-date");
    expect(formatDate("2026-01-15T10:30:00Z")).toContain("2026");
  });

  it("ermittelt den Gewinner nach Score und Tempo", () => {
    expect(leader([])).toBeNull();
    expect(leader([summary(0, 0, 1000)])).toBeNull();
    expect(leader([summary(0, 0.5, 2000), summary(1, 1, 5000)])).toBe(1);
    expect(leader([summary(0, 1, 2000), summary(1, 1, 5000)])).toBe(0);
    expect(leader([summary(0, 1, 2000), summary(1, 1, 2000)])).toBeNull();
  });
});
