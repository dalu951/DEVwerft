import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args), Channel: class {} }));

import { blockText, budgetQuestion, parseLimit, withBudget, type BudgetBlock } from "./budget.svelte";
import { formatTokens } from "./history";
import { t } from "./i18n/index.svelte";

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
