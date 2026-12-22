import { describe, expect, it } from "vitest";
import { apiName, fitHint, harnessApis, harnessLabels, templates } from "./models";

describe("models helpers", () => {
  it("listet alle sechs Agenten und ihre kompatiblen APIs", () => {
    expect(harnessLabels).toHaveLength(6);
    expect(harnessApis.claude).toEqual(["anthropic"]);
    expect(harnessApis.codex).toEqual(["openai"]);
    expect(harnessApis.gemini).toEqual([]);
    expect(harnessApis.kimi).toContain("openai");
  });

  it("erstellt verständliche Hinweise und API-Namen", () => {
    expect(fitHint("gemini")).toBeTruthy();
    expect(fitHint("codex")).toContain("OpenAI");
    expect(fitHint("claude")).toContain("Anthropic");
    expect(apiName.openai).toBeTruthy();
    expect(apiName.anthropic).toBeTruthy();
    expect(templates.length).toBeGreaterThanOrEqual(3);
  });
});
