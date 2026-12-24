import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args), Channel: class {} }));

import { i18n } from "./i18n/index.svelte";
import {
  asksFirst,
  estimateText,
  opinionText,
  reviewApi,
  reviewerText,
  stepText,
  type Finding,
  type ReviewPreview,
} from "./review";

const preview = (parts: number, cost_usd: number | null): ReviewPreview => ({
  parts,
  files: ["a.rs"],
  skipped: [],
  reviewers: ["claude"],
  estimate: { runs: 5, tokens: 200_000, cost_usd },
});

const finding = (patch: Partial<Finding>): Finding => ({
  severity: "high",
  file: "a.rs",
  line: 1,
  message: "Überlauf",
  found_by: "claude",
  opinion: null,
  ...patch,
});

describe("Große Pull Requests", () => {
  beforeEach(() => {
    invoke.mockReset();
    i18n.set("de");
  });

  it("fragt erst ab zwei Portionen und nennt die Kosten", () => {
    expect(asksFirst(preview(1, 1))).toBe(false);
    expect(asksFirst(preview(4, 1))).toBe(true);
    expect(estimateText(preview(4, 1.5))).toMatch(/Höchstens 5 Läufe.*200.*1,50/);
    expect(estimateText(preview(4, null))).toContain("Den Preis kennt DEVwerft erst");
  });

  it("sagt, welcher Agent woran arbeitet", () => {
    expect(stepText({ step: "part", harness: "codex", part: 2, of: 5 })).toBe("Codex prüft Teil 2 von 5");
    expect(stepText({ step: "part", harness: "codex", part: 1, of: 1 })).toBe("Codex prüft die Änderungen");
    expect(stepText({ step: "merge", harness: "claude" })).toBe("Claude Code führt die Teile zusammen");
  });

  it("zeigt Einigkeit, Widerspruch und fehlende Gegenprüfung", () => {
    expect(opinionText(finding({ found_by: null }))).toBe("");
    expect(opinionText(finding({}))).toBe("Nur von Claude Code, ohne Gegenprüfung");
    const says = (stance: "agree" | "disagree") =>
      opinionText(finding({ opinion: { by: "codex", stance, reason: "Der Wert ist fest." } }));
    expect(says("agree")).toBe("Claude Code und Codex sind sich einig");
    expect(says("disagree")).toBe("Von Claude Code. Codex widerspricht: Der Wert ist fest.");
  });

  it("nennt je Agent Urteil und Lücken", () => {
    const base = { harness: "codex" as const, verdict: "approve" as const, missed: [], error: null };
    expect(reviewerText(base)).toBe("Codex: Sieht gut aus");
    expect(reviewerText({ ...base, missed: ["a", "b"] })).toContain("2 Dateien nicht geprüft");
    expect(reviewerText({ ...base, verdict: null, error: "Nicht angemeldet." })).toBe(
      "Codex hat nicht geprüft. Nicht angemeldet.",
    );
  });

  it("holt die Vorschau und hält an", async () => {
    invoke.mockResolvedValue(null);
    await reviewApi.preview("/p", 7);
    expect(invoke).toHaveBeenLastCalledWith("review_preview", { repo: "/p", number: 7 });
    await reviewApi.stop("/p", 7);
    expect(invoke).toHaveBeenLastCalledWith("review_stop", { repo: "/p", number: 7 });
  });

  it("startet mit Rückmeldung und schickt den Kommentar ab", async () => {
    invoke.mockResolvedValue(null);
    await reviewApi.start("/p", 7, true, () => {});
    expect(invoke).toHaveBeenLastCalledWith(
      "review_start",
      expect.objectContaining({ repo: "/p", number: 7, hooks: true, overBudget: false }),
    );
    await reviewApi.overview("/p");
    expect(invoke).toHaveBeenLastCalledWith("review_overview", { repo: "/p" });
  });
});
