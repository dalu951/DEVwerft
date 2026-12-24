import { describe, expect, it } from "vitest";
import { apiName, fitHint, harnessApis, harnessLabels, offeredTemplates, templates } from "./models";

describe("models helpers", () => {
  it("listet alle Agenten und ihre kompatiblen APIs", () => {
    expect(harnessLabels).toHaveLength(7);
    expect(harnessApis.claude).toEqual(["anthropic"]);
    expect(harnessApis.codex).toEqual(["openai"]);
    expect(harnessApis.gemini).toEqual([]);
    expect(harnessApis.antigravity).toEqual([]);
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

  it("bietet das Abo nur mit eingebauter Adresse oder für vorhandene Profile an", () => {
    const ids = (abo: boolean, url: string) => offeredTemplates(abo, url).map((tpl) => tpl.id);
    expect(ids(false, "")).toEqual(["openai", "anthropic"]);
    expect(ids(false, "https://abo.example")).toEqual(["abo", "openai", "anthropic"]);
    // Wer schon ein Abo-Profil hat, kann es weiter bearbeiten, ohne dass es seine Art verliert.
    expect(ids(true, "")).toContain("abo");
  });

  it("zeigt im normalen Bau kein Abo als erste Wahl", () => {
    expect(offeredTemplates()[0].id).toBe("openai");
  });
});
