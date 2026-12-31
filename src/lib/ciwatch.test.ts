import { describe, expect, it } from "vitest";
import { lastActivity, sortShaky, stepStates, type RepairEvent, type Shaky } from "#lib/ciwatch";

const shaky = (name: string, times: number): Shaky => ({ name, check: "Tests", times, last: 0, excerpt: null });

describe("CI-Wächter", () => {
  it("schlägt die Reparatur erst ab dem dritten Mal vor", () => {
    const { suggested, noted } = sortShaky([shaky("a", 4), shaky("b", 3), shaky("c", 2)]);
    expect(suggested.map((s) => s.name)).toEqual(["a", "b"]);
    expect(noted.map((s) => s.name)).toEqual(["c"]);
  });

  it("zeigt je Schritt den letzten Stand", () => {
    const events: RepairEvent[] = [
      { kind: "step", step: "fix", state: "running", detail: "Tests" },
      { kind: "activity", tool: "Edit", detail: "a.rs" },
      { kind: "step", step: "fix", state: "done", detail: "" },
    ];
    expect(stepStates(events)).toEqual({ fix: { state: "done", detail: "Tests" } });
    expect(lastActivity(events)?.detail).toBe("a.rs");
  });
});
