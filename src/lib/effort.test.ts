import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { duration } from "#lib/duration";
import { costSpan, exceeded, limitText, money, notes, outlookText, paid, readLimit, shares, shownLimit, timeSpan, type Effort, type Forecast } from "#lib/effort";
import { i18n } from "#lib/i18n/index.svelte";

const forecast = (more: Partial<Forecast> = {}): Forecast => ({
  billing: "usage",
  minutes: { from: 40, to: 120 },
  cents: { from: 1_000, to: 3_000 },
  learned_from: 0,
  limit: { unit: "cents", max: 4_500 },
  ...more,
});

const effort = (seconds: number, cents: number | null, guess: Forecast | null = forecast()): Effort => ({
  spent: { seconds, cents },
  done: false,
  forecast: guess,
  limit: null,
  wishes: 0,
  choices: [],
  quota: [],
});

beforeEach(() => i18n.set("de"));
afterEach(() => i18n.set("de"));

const plain = (text: string | null) => text?.replace(/\s/g, " ");

describe("Dauer und Kosten", () => {
  it("sagt nach den ersten Schritten, womit am Ende zu rechnen ist", () => {
    const outlook = { minutes: { from: 50, to: 75 }, cents: { from: 1_200, to: 1_700 } };
    const paying = { ...effort(600, 300), outlook };
    expect(plain(outlookText(paying))).toBe("Am Ende rechne ich mit 50 Min. bis 1 Std. 15 Min. und 12 $ bis 17 $, gemessen an den fertigen Schritten.");
    const plan = { ...effort(600, 300, forecast({ billing: "plan", cents: null })), outlook };
    expect(outlookText(plan)).toBe("Am Ende rechne ich mit 50 Min. bis 1 Std. 15 Min., gemessen an den fertigen Schritten.");
    expect(outlookText(effort(600, 300))).toBeNull();
  });

  it("teilt den Verbrauch nach Schritten auf", () => {
    const part = (phase: "plan" | "implement" | "review", model: string | null, cost_usd: number, tokens: number) => ({ phase, model, runs: 1, cost_usd, tokens });
    // Kosten gewichten: Das kleinere Modell schrieb mehr, kostete aber weniger.
    expect(shares([part("implement", "sonnet", 1, 9_000), part("review", null, 3, 1_000)])).toEqual([
      { phase: "review", model: null, percent: 75 },
      { phase: "implement", model: "sonnet", percent: 25 },
    ]);
    // Fehlt irgendwo ein Preis, zählt die Textmenge.
    expect(shares([part("implement", "sonnet", 0, 9_000), part("review", null, 3, 1_000), part("plan", null, 0, 0)]).map((p) => p.percent)).toEqual([90, 10]);
    expect(shares([])).toEqual([]);
    expect(shares([part("plan", null, 0, 0)])).toEqual([]);
  });

  it("nennt Zeiten und Beträge als Spanne", () => {
    expect([0.4, 59.6, 90, 120].map(duration)).toEqual(["unter 1 Min.", "1 Std.", "1 Std. 30 Min.", "2 Std."]);
    expect(timeSpan(forecast())).toBe("40 Min. bis 2 Std.");
    expect(plain(costSpan(forecast()))).toBe("10 $ bis 30 $");
    expect(plain(money(1_250))).toBe("12,50 $");
    expect(costSpan(forecast({ cents: null }))).toBeNull();
    i18n.set("en");
    expect(costSpan(forecast())).toBe("$10 to $30");
  });

  it("sagt, worauf sich die Schätzung stützt und was sie bedeutet", () => {
    const text = (more: Partial<Forecast>) => notes(forecast(more)).join(" ");
    expect(text({})).toContain("grob geschätzt");
    expect(text({ learned_from: 1 })).toContain("aus deinem letzten Produkt");
    expect(text({ learned_from: 3 })).toContain("aus deinen letzten 3 Produkten");
    expect(text({ learned_from: 4, judged: 4, hits: 3 })).toContain("3 von 4 Schätzungen haben gestimmt");
    expect(text({ learned_from: 4, judged: 0 })).not.toContain("gestimmt");
    expect(text({ billing: "plan", cents: null })).toContain("Kontingents");
    expect(text({ billing: "own", cents: null })).toContain("kostet nichts");
    expect(text({ billing: "unknown" })).toContain("falls du nach Verbrauch bezahlst");
    expect(text({ cents: null })).toContain("noch nicht schätzen");
    expect(text({ untried: true })).toContain("Spanne weiter");
    expect(text({ untried: false })).not.toContain("Ausgewogen");
  });

  it("zeigt Geld nur, wo es zählt", () => {
    expect(["usage", "unknown", "plan", "own"].map((billing) => paid(forecast({ billing } as Partial<Forecast>)))).toEqual([true, true, false, false]);
    expect(paid(null)).toBe(false);
  });

  it("merkt, wenn die Schätzung nicht reicht", () => {
    expect(exceeded(effort(60, 100))).toBeNull();
    expect(exceeded(effort(60, 3_001))).toContain("kostet mehr");
    expect(exceeded(effort(121 * 60, null))).toContain("dauert länger");
    expect(exceeded(effort(60, 9_000, forecast({ billing: "plan", cents: null })))).toBeNull();
    expect(exceeded(effort(9e6, 9e6, null))).toBeNull();
  });

  it("liest und zeigt die Grenze in Dollar und Stunden", () => {
    expect(readLimit("cents", "12,5")).toEqual({ unit: "cents", max: 1_250 });
    expect(readLimit("minutes", 1.5)).toEqual({ unit: "minutes", max: 90 });
    for (const bad of ["", null, "0", "-3", "abc"]) expect(readLimit("cents", bad)).toBeNull();
    expect(shownLimit({ unit: "cents", max: 4_500 })).toBe(45);
    expect(shownLimit({ unit: "minutes", max: 90 })).toBe(1.5);
    expect(plain(limitText({ unit: "cents", max: 4_500 }))).toBe("45 $");
    expect(limitText({ unit: "minutes", max: 90 })).toBe("1 Std. 30 Min.");
  });
});
