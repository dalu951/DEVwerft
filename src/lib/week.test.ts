import { afterEach, describe, expect, it } from "vitest";
import { periodEnd, periodStart, type UsageTotals } from "#lib/history";
import { i18n } from "#lib/i18n/index.svelte";
import { allSections } from "#lib/sections";
import { usageWish } from "#lib/usageWish.svelte";
import { areaOf, figureText, isQuiet, spentText, weekLabel, type Figure, type Week, type What } from "./week";

const usage = (over: Partial<UsageTotals> = {}): UsageTotals => ({ runs: 0, cost_usd: 0, priced_runs: 0, input_tokens: 0, output_tokens: 0, ...over });
const figure = (what: What, count: number, over: Partial<Figure> = {}): Figure => ({ what, count, failed: 0, at_least: false, ...over });
const week = (over: Partial<Week> = {}): Week => ({ span: { monday: "2026-12-21", from: 0, until: 1 }, projects: [], usage: usage(), unread: [], ...over });
const all: What[] = ["ready", "step", "release", "renewal", "session", "flow", "pin", "automation", "care", "proposal"];

afterEach(() => i18n.set("de"));

describe("Wochenüberblick", () => {
  it("hat für jede Zahl einen Satz und einen Bereich", () => {
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      for (const what of all) {
        for (const count of [1, 3]) expect(figureText(figure(what, count))).not.toMatch(/week\.|\{/);
        expect(allSections).toContain(areaOf(what));
      }
    }
  });

  it("nennt Gescheitertes und sagt, wenn es mehr gewesen sein können", () => {
    i18n.set("de");
    expect(figureText(figure("session", 4, { failed: 1 }))).toBe("4 Sitzungen begonnen, einmal gescheitert");
    expect(figureText(figure("automation", 30, { failed: 2, at_least: true }))).toBe("mindestens 30 Läufe von Automationen, 2 davon gescheitert");
  });

  it("nennt Kosten nur, wenn der Agent welche meldet", () => {
    i18n.set("de");
    expect(spentText(usage({ runs: 1 }))).toBe("1 Lauf");
    expect(spentText(usage({ runs: 3, input_tokens: 900, output_tokens: 50 }))).toBe("3 Läufe · 950 Tokens");
    expect(spentText(usage({ runs: 3, priced_runs: 2, cost_usd: 4.2 }))).toMatch(/^3 Läufe · 4,20.\$ für 2 davon$/);
    expect(spentText(usage({ runs: 2, priced_runs: 2, cost_usd: 4.2 }))).toMatch(/^2 Läufe · 4,20.\$$/);
  });

  it("ist nur ruhig, wenn alles lesbar war und nichts lief", () => {
    expect(isQuiet(week())).toBe(true);
    expect(isQuiet(week({ usage: usage({ runs: 1 }) }))).toBe(false);
    expect(isQuiet(week({ unread: ["usage"] }))).toBe(false);
  });

  it("nennt die Tage der Woche, auch über den Jahreswechsel", () => {
    i18n.set("de");
    expect(weekLabel("2026-12-21")).toMatch(/^21\..*27\. Dezember$/);
    expect(weekLabel("2026-12-28")).toMatch(/28\. Dezember.*3\. Januar/);
  });

  it("zeigt im Verbrauch genau dieselbe Woche", () => {
    const at = (...day: [number, number, number]) => new Date(...day).getTime() / 1000;
    // Donnerstag, Montag früh und Sonntag spät.
    for (const [now, from, until] of [
      [new Date(2026, 11, 31, 15), at(2026, 11, 21), at(2026, 11, 28)],
      [new Date(2026, 11, 28, 0), at(2026, 11, 21), at(2026, 11, 28)],
      [new Date(2027, 0, 3, 23, 59), at(2026, 11, 21), at(2026, 11, 28)],
    ] as const) {
      expect([periodStart("last-week", now), periodEnd("last-week", now)]).toEqual([from, until]);
    }
    expect(periodEnd("month")).toBeNull();
  });

  it("gibt den gewünschten Zeitraum einmal weiter", () => {
    usageWish.period = "last-week";
    expect(usageWish.take()).toBe("last-week");
    expect(usageWish.take()).toBeNull();
  });
});
