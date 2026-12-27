import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args), Channel: class {} }));

import { blockText, budgetQuestion, parseLimit, raiseLabel, raiseLimit, raised, suggestLimit, withBudget, type BudgetBlock } from "./budget.svelte";
import { formatTokens } from "./history";
import { i18n, t } from "./i18n/index.svelte";

const block: BudgetBlock = { scope: "project", unit: "tokens", spent: 1_500_000, limit: 1_000_000 };

describe("withBudget", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("startet ohne Nachfrage, solange Budget da ist", async () => {
    invoke.mockResolvedValue(null);
    const start = vi.fn(async () => 7);
    expect(await withBudget("/a", start)).toBe(7);
    expect(invoke).toHaveBeenCalledWith("usage_budget_check", { project: "/a" });
    expect(start).toHaveBeenCalledWith(false);
  });

  it("fragt bei aufgebrauchtem Budget und startet erst nach Zustimmung", async () => {
    invoke.mockResolvedValue(block);
    const start = vi.fn(async () => 7);
    const run = withBudget("/a", start);
    await vi.waitFor(() => expect(budgetQuestion.block).toEqual(block));
    expect(start).not.toHaveBeenCalled();
    budgetQuestion.answer(true);
    expect(await run).toBe(7);
    expect(start).toHaveBeenCalledWith(true);
    expect(budgetQuestion.block).toBeNull();
  });

  it("startet nach einem Nein nicht", async () => {
    invoke.mockResolvedValue(block);
    const start = vi.fn(async () => 7);
    const run = withBudget("/a", start);
    const refused = expect(run).rejects.toBe(t("budget.declined"));
    await vi.waitFor(() => expect(budgetQuestion.block).not.toBeNull());
    budgetQuestion.answer(false);
    await refused;
    expect(start).not.toHaveBeenCalled();
  });

  it("überlässt dem Backend die Entscheidung, wenn die Vorabfrage scheitert", async () => {
    invoke.mockImplementation(async () => {
      throw new Error("kaputt");
    });
    const start = vi.fn(async () => 7);
    await withBudget(null, start);
    expect(start).toHaveBeenCalledWith(false);
  });

  it("lehnt eine alte Frage ab, wenn eine neue kommt", async () => {
    const first = budgetQuestion.ask(block);
    const second = budgetQuestion.ask(block);
    expect(await first).toBe(false);
    budgetQuestion.answer(true);
    expect(await second).toBe(true);
  });
});

describe("Texte und Eingaben", () => {
  it("nennt Einheit und Bereich", () => {
    expect(blockText(block)).toBe(
      t("budget.usedUpProject", { spent: formatTokens(1_500_000), limit: t("history.tokens", { n: formatTokens(1_000_000) }) }),
    );
    expect(blockText({ ...block, scope: "total", unit: "usd", spent: 12, limit: 10 })).toContain("12");
  });

  it("liest Grenzen aus Text und Zahl", () => {
    expect(parseLimit("")).toBeNull();
    expect(parseLimit(null)).toBeNull();
    expect(parseLimit(0)).toBeNull();
    expect(parseLimit("2,5")).toBe(2.5);
    expect(parseLimit(1.5, 1_000_000)).toBe(1_500_000);
    expect(parseLimit("abc")).toBeNaN();
  });
});

describe("Grenze anheben", () => {
  const config = { monthly_usd: 10, warn_percent: 80, per_project_usd: { "/b": 3 }, monthly_tokens: null, per_project_tokens: {} };

  beforeEach(() => {
    invoke.mockReset();
  });

  it("schlägt mehr vor, als schon verbraucht ist", () => {
    expect(suggestLimit({ scope: "total", unit: "usd", spent: 12, limit: 10 })).toBe(20);
    expect(suggestLimit({ scope: "total", unit: "usd", spent: 100, limit: 0.5 })).toBe(150);
    expect(suggestLimit(block)).toBe(2.25);
    expect(suggestLimit({ ...block, spent: 2, limit: 1 })).toBe(0.01);
  });

  it("ändert nur die erreichte Grenze", () => {
    expect(raised(config, { scope: "total", unit: "usd", spent: 12, limit: 10 }, "/a", 20)).toEqual({ ...config, monthly_usd: 20 });
    expect(raised(config, { scope: "total", unit: "tokens", spent: 2, limit: 1 }, "/a", 5)).toEqual({ ...config, monthly_tokens: 5 });
    expect(raised(config, { scope: "project", unit: "usd", spent: 2, limit: 1 }, "/a", 5).per_project_usd).toEqual({ "/a": 5, "/b": 3 });
    expect(raised(config, block, "/a", 5).per_project_tokens).toEqual({ "/a": 5 });
  });

  it("speichert und nennt die nächste Grenze, die im Weg steht", async () => {
    const next: BudgetBlock = { scope: "total", unit: "usd", spent: 12, limit: 10 };
    invoke.mockImplementation(async (command: string) => (command === "usage_budget_get" ? config : command === "journey_budget_check" ? next : null));
    expect(await raiseLimit(block, "/a", "2,5")).toEqual(next);
    expect(invoke).toHaveBeenCalledWith("usage_budget_save", { config: { ...config, per_project_tokens: { "/a": 2_500_000 } } });
  });

  it("hebt die eigene Grenze eines Produkts am Produkt an", async () => {
    invoke.mockResolvedValue(null);
    const usd: BudgetBlock = { scope: "product", unit: "usd", spent: 12.4, limit: 12 };
    expect(await raiseLimit(usd, "/a", "25,5")).toBeNull();
    expect(invoke).toHaveBeenCalledWith("journey_limit", { project: "/a", limit: { unit: "cents", max: 2_550 } });
    const time: BudgetBlock = { scope: "product", unit: "minutes", spent: 95, limit: 90 };
    expect(suggestLimit(time)).toBe(3);
    await raiseLimit(time, "/a", 2.5);
    expect(invoke).toHaveBeenCalledWith("journey_limit", { project: "/a", limit: { unit: "minutes", max: 150 } });
    await expect(raiseLimit(time, "/a", 1.5)).rejects.toBe(t("budget.raiseTooLow"));
    expect(invoke).not.toHaveBeenCalledWith("usage_budget_save", expect.anything());
    i18n.set("de");
    expect(blockText(time)).toBe("Mit 1 Std. 35 Min. ist die Grenze von 1 Std. 30 Min. für diesen Bau erreicht.");
    expect([usd, time, block].map(raiseLabel)).toEqual(["effort.raiseUsd", "effort.raiseHours", "budget.raiseTokens"]);
  });

  it("nimmt keine Grenze an, die schon erreicht ist", async () => {
    for (const input of ["", "1,5", "abc", null]) await expect(raiseLimit(block, "/a", input)).rejects.toBe(t("budget.raiseTooLow"));
    expect(invoke).not.toHaveBeenCalled();
  });
});
