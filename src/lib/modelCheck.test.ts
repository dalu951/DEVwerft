import { describe, expect, it } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import modelCheckTexts from "#lib/i18n/messages/modelCheck";
import { gradeOf, nextStep, stepResult, type CheckStep, type Finding, type ModelCheck } from "./modelCheck";

const step = (kind: CheckStep["kind"], grade: CheckStep["grade"], finding: Finding): CheckStep => ({
  kind,
  grade,
  finding,
});

const check = (steps: CheckStep[], context = 64_000): ModelCheck => ({
  checked_at: "2026-12-23T12:00:00Z",
  server: "ollama",
  steps,
  context,
  declared: null,
  first_ms: 2500,
  speed: 40,
});

describe("Probe für eigene Modelle", () => {
  it("der schlechteste Teil bestimmt das Ergebnis", () => {
    const good = step("tools", "good", "fine");
    const weak = step("speed", "weak", "slow");
    const bad = step("context", "bad", "context-small");
    expect(gradeOf(check([good]))).toBe("good");
    expect(gradeOf(check([good, weak]))).toBe("weak");
    expect(gradeOf(check([weak, bad, good]))).toBe("bad");
  });

  it("nennt für jeden Befund einen nächsten Schritt in Worten", () => {
    const findings = Object.keys(modelCheckTexts.de)
      .filter((key) => key.startsWith("modelCheck.found."))
      .map((key) => key.replace("modelCheck.found.", "") as Finding);
    expect(findings).toHaveLength(15);
    for (const server of ["ollama", "llama-cpp", "lm-studio", "vllm", "unknown"] as const) {
      for (const finding of findings) {
        const next = nextStep(step("tools", "bad", finding), server);
        if (finding === "fine") expect(next).toBeNull();
        else expect(next, `${server} ${finding}`).not.toMatch(/^modelCheck\.|^$/);
      }
    }
  });

  it("passt den Rat an den Server an", () => {
    const small = step("context", "bad", "context-small");
    expect(nextStep(small, "ollama")).toContain("OLLAMA_CONTEXT_LENGTH=64000");
    expect(nextStep(small, "vllm")).toContain("--max-model-len");
    expect(nextStep(step("tools", "bad", "tool-as-text"), "llama-cpp")).toContain("--jinja");
  });

  it("nennt Messwerte in der Schreibweise der Sprache", () => {
    const small = step("context", "bad", "context-small");
    expect(stepResult(small, check([small], 4_000))).toContain(i18n.locale === "de" ? "4.000" : "4,000");
    expect(stepResult(step("speed", "good", "fine"), check([]))).toContain("40");
    expect(stepResult(small, check([small], 0))).toBe(stepResult(small));
  });
});
