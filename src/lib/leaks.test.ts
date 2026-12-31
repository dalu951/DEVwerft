import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("#lib/tauri", () => ({ invoke }));

import { i18n, modules } from "./i18n/index.svelte";
import { leakOrigin, leakStep, leakTitle, leakWish, leaksApi, openLeaks, type Leak } from "./leaks";

const PROVIDERS = ["aws", "github", "gitlab", "slack", "stripe", "google", "anthropic", "openrouter", "openai", "supabase", "npm"];

const leak = (over: Partial<Leak> = {}): Leak => ({
  id: "1",
  rule: "GitHub-Token",
  tail: "Zz9Q",
  origin: { commit: "abcd1234", at: 1_798_700_000, file: "config.js", line: 3 },
  current: [],
  settled: null,
  provider: { id: "github", name: "GitHub", create: "https://github.com/settings/tokens", revoke: "https://github.com/settings/tokens" },
  ...over,
});

describe("Verratene Schlüssel", () => {
  const before = i18n.locale;
  beforeEach(() => (i18n.locale = "de"));
  afterEach(() => (i18n.locale = before));

  it("nennt Anbieter, Ende und Herkunft", () => {
    expect(leakTitle(leak())).toBe("Schlüssel für GitHub, endet auf Zz9Q");
    expect(leakTitle(leak({ provider: null, rule: "Privater Schlüssel", tail: "" }))).toBe("Privater Schlüssel");
    expect(leakTitle(leak({ provider: null, rule: "Zugangsdaten im Klartext", tail: "" }))).toBe("Passwort oder Schlüssel im Klartext");
    expect(leakOrigin(leak().origin!)).toMatch(/2026: config\.js, Zeile 3, Commit abcd1234\.$/);
  });

  it("hat für jeden Anbieter eigene Schritte in beiden Sprachen", () => {
    const own = modules.find((m) => "leaks.title" in m.de)!;
    for (const messages of [own.de, own.en] as Record<string, unknown>[]) {
      for (const id of [...PROVIDERS, "other"]) {
        expect(messages[`leaks.create.${id}`], id).toBeTruthy();
        expect(messages[`leaks.revoke.${id}`], id).toBeTruthy();
      }
    }
    expect(leakStep(leak(), "revoke")).toContain("Delete");
    expect(leakStep(leak({ provider: null }), "create")).toContain("Ersatz");
  });

  it("bittet den Agenten, ohne den Schlüssel zu nennen", () => {
    const current = [
      { file: "a.js", line: 1 },
      { file: "a.js", line: 9 },
      { file: "b.js", line: 2 },
    ];
    const text = leakWish(leak({ current }));
    expect(text).toContain("GitHub aus dem Code in a.js, b.js.");
    expect(text).not.toContain("Zz9Q");
    expect(leakWish(leak({ current, provider: null }))).toContain("Zugangsdaten aus dem Code in a.js, b.js.");
  });

  it("zählt nur Offenes und reicht Entscheidungen weiter", async () => {
    const done = leak({ id: "2", settled: { verdict: "revoked", at: 1 } });
    expect(openLeaks({ list: [leak(), done], shallow: false }).map((l) => l.id)).toEqual(["1"]);
    expect(openLeaks(null)).toEqual([]);
    await leaksApi.scan("/p");
    expect(invoke).toHaveBeenLastCalledWith("leaks_scan", { project: "/p" });
    await leaksApi.settle("/p", "1", "revoked");
    expect(invoke).toHaveBeenLastCalledWith("leaks_settle", { project: "/p", id: "1", verdict: "revoked" });
  });
});
