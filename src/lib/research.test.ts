import { describe, expect, it } from "vitest";
import {
  applyResearchEvent,
  emptyResearch,
  ludmanagerBadge,
  roleLabel,
  skillLabel,
  stepHint,
  stepTitle,
} from "./research";

describe("research helpers", () => {
  it("initialisiert und aktualisiert Forschungsschritte", () => {
    const view = emptyResearch();
    expect(view.inventory.state).toBe("waiting");
    applyResearchEvent(view, { kind: "step", step: "inventory", state: "running", detail: "Scanne …" });
    expect(view.inventory).toEqual({ state: "running", detail: "Scanne …" });
    applyResearchEvent(view, { kind: "step", step: "inventory", state: "running", detail: "" });
    expect(view.inventory.detail).toBe("Scanne …");
    applyResearchEvent(view, { kind: "step", step: "inventory", state: "done", detail: "" });
    expect(view.inventory).toEqual({ state: "done", detail: "" });
    applyResearchEvent(view, { kind: "activity", tool: "read", detail: "README.md" });
    expect(view.inventory.state).toBe("done");
  });

  it("übersetzt Rollen, Skill-Status, Schritte und Ludmanager-Badges", () => {
    expect(stepTitle("explore")).toBeTruthy();
    expect(stepHint("decide")).toBeTruthy();
    expect(roleLabel("security-reviewer")).toBeTruthy();
    expect(roleLabel("custom_helper")).toBe("Custom helper");
    expect(skillLabel("installed")).toBeTruthy();
    expect(skillLabel("unknown")).toBe("");
    expect(ludmanagerBadge(null).tone).toBe("ui-neutral");
    expect(ludmanagerBadge({ url: "http://x", status: { state: "active", tools: [] }, message: "" }).tone).toBe("ui-ok");
    expect(ludmanagerBadge({ url: "http://x", status: { state: "invalid-key" }, message: "" }).tone).toBe("ui-err");
    expect(ludmanagerBadge({ url: "http://x", status: { state: "no-subscription" }, message: "" }).tone).toBe(
      "ui-warn",
    );
  });
});
