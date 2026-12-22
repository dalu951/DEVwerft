import { describe, expect, it } from "vitest";
import { filterSkills, projectTargets, skillOrigins, type Skill } from "./skills";

const sample: Skill[] = [
  {
    id: "skill:tdd-workflow",
    name: "tdd-workflow",
    description: "Test-driven workflow",
    origin: "ECC",
    module_ids: ["workflow-quality"],
    installed: true,
    bundled_with: [],
  },
  {
    id: "skill:custom-ui",
    name: "custom-ui",
    description: "UI patterns",
    origin: "Community",
    module_ids: ["custom"],
    installed: false,
    bundled_with: [],
  },
];

describe("Skills-Filter", () => {
  it("filtert nach Herkunft, Status und Suchbegriff", () => {
    expect(skillOrigins(sample)).toEqual(["Community", "ECC"]);
    expect(filterSkills(sample, "", "all", "Community").map((s) => s.name)).toEqual(["custom-ui"]);
    expect(filterSkills(sample, "test", "installed", "ECC").map((s) => s.name)).toEqual(["tdd-workflow"]);
    expect(filterSkills(sample, "test", "available", "ECC")).toEqual([]);
  });

  it("enthält alle projektbezogenen Ziele", () => {
    expect(projectTargets.map((t) => t.id)).toContain("claude-project");
    expect(projectTargets.map((t) => t.id)).toContain("gemini");
  });
});
