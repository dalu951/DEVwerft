import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen, ensureTrusted } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn(), ensureTrusted: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("#lib/trust.svelte", () => ({ ensureTrusted }));

import { activityText, culprits, huntApi, outcomeText, verdictText, type HuntRequest, type Outcome } from "./hunt.svelte";
import { i18n } from "./i18n/index.svelte";

const commit = { id: "abcdef1234", summary: "Rabatt", author: "Mia", time: 1 };
const request: HuntRequest = { check: "npm test", setup: "", carry: [], good: null, message: null, description: "" };

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(null);
  listen.mockReset().mockResolvedValue(() => {});
  ensureTrusted.mockReset().mockResolvedValue(undefined);
});
afterEach(() => i18n.set("de"));

describe("Fehlersuche", () => {
  it("startet erst nach der Freigabe des Projekts", async () => {
    await huntApi.start("/p", request);
    expect(ensureTrusted).toHaveBeenCalledWith("/p");
    expect(invoke).toHaveBeenCalledWith("hunt_start", { project: "/p", request });
  });

  it("startet nicht, wenn der Mensch die Freigabe ablehnt", async () => {
    ensureTrusted.mockRejectedValue(new Error("abgelehnt"));
    await expect(huntApi.start("/p", request)).rejects.toThrow("abgelehnt");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("holt den Auftrag für den Agenten in der Sprache der App", async () => {
    i18n.set("en");
    await huntApi.brief("/p");
    expect(invoke).toHaveBeenCalledWith("hunt_brief", { project: "/p", answer: "en" });
  });

  it("reicht die übrigen Aufrufe weiter", async () => {
    await huntApi.options("/p");
    await huntApi.view("/p");
    await huntApi.stop("/p");
    await huntApi.clear("/p");
    expect(invoke.mock.calls).toEqual(["hunt_options", "hunt_view", "hunt_stop", "hunt_clear"].map((name) => [name, { project: "/p" }]));
  });

  it("hört nur auf das eigene Projekt", async () => {
    const changed = vi.fn();
    await huntApi.onChanged("/p", changed);
    const handler = listen.mock.calls[0][1];
    handler({ payload: "/anderes" });
    expect(changed).not.toHaveBeenCalled();
    handler({ payload: "/p" });
    expect(changed).toHaveBeenCalledOnce();
  });

  it("nennt bei unklaren Ständen den Grund", () => {
    expect(verdictText({ verdict: "good", reason: null })).toBe("Fehler nicht da");
    expect(verdictText({ verdict: "bad", reason: null })).toBe("Fehler da");
    expect(verdictText({ verdict: "unclear", reason: null })).toBe("Unklar");
    expect(verdictText({ verdict: "unclear", reason: "setup" })).toBe("Die Einrichtung ist gescheitert");
    expect(activityText("checking")).toBe("Wird geprüft");
  });

  it("erklärt jedes Ergebnis in beiden Sprachen und warnt bei wackeligen Funden", () => {
    const step = { commit, verdict: "unclear", reason: "missing", output: "" } as const;
    const outcomes: Outcome[] = [
      { outcome: "found", commit, steady: true },
      { outcome: "found", commit, steady: false },
      { outcome: "suspects", commits: [commit], total: 3 },
      { outcome: "not-shown" },
      { outcome: "always", oldest: commit },
      { outcome: "unusable", step },
      { outcome: "stopped" },
    ];
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      const texts = outcomes.map(outcomeText);
      expect(new Set(texts.map((x) => x.title + x.text)).size).toBe(outcomes.length);
      expect(texts.map((x) => x.tone)).toEqual(["ok", "warn", "warn", "warn", "warn", "warn", "warn"]);
      for (const { title, text } of texts) expect(title + text).not.toMatch(/hunt\.|\{/);
    }
  });

  it("bietet nur bei einem Fund Commits an", () => {
    expect(culprits(null)).toEqual([]);
    expect(culprits({ outcome: "not-shown" })).toEqual([]);
    expect(culprits({ outcome: "found", commit, steady: true })).toEqual([commit]);
    expect(culprits({ outcome: "suspects", commits: [commit, commit], total: 5 })).toHaveLength(2);
  });
});
