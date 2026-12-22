import { describe, expect, it } from "vitest";
import { approvalTitle, autonomyHint, fitAutonomy, type HarnessInfo } from "./harness";

const base: HarnessInfo = {
  kind: "claude",
  label: "Claude Code",
  target: "claude",
  installed: true,
  version: "1.0",
  autonomy: ["read-only", "careful", "autonomous"],
  model_apis: ["anthropic"],
  setup_scope: "home",
  live_questions: true,
};

describe("harness helpers", () => {
  it("wählt engste unterstützte Freiheitsstufe", () => {
    expect(fitAutonomy(base, "careful")).toBe("careful");
    expect(fitAutonomy({ ...base, autonomy: ["autonomous"] }, "read-only")).toBe("autonomous");
    expect(fitAutonomy(undefined, "read-only")).toBe("read-only");
  });

  it("zeigt Hinweis nur bei eingeschränkter Freiheitsstufe", () => {
    expect(autonomyHint(base)).toBeNull();
    expect(autonomyHint(undefined)).toBeNull();
    expect(autonomyHint({ ...base, autonomy: ["autonomous"] })).toContain("Claude Code");
  });

  it("liefert verständliche Titel für Freigaben", () => {
    expect(approvalTitle("Bash")).toBeTruthy();
    expect(approvalTitle("Edit")).toBeTruthy();
    expect(approvalTitle("Write")).toBeTruthy();
    expect(approvalTitle("WebFetch")).toBeTruthy();
    expect(approvalTitle("WebSearch")).toBeTruthy();
    expect(approvalTitle("ExitPlanMode")).toBeTruthy();
    expect(approvalTitle("CustomTool")).toBeTruthy();
  });
});
