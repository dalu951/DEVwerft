import { beforeEach, describe, expect, it } from "vitest";

import { checkedLines, openPoints, renewalLines, reportSummary, type CareReport, type Gap } from "#lib/careReport";
import { i18n } from "#lib/i18n/index.svelte";

const report = (more: Partial<CareReport> = {}): CareReport => ({
  at: 9,
  checks: 2,
  blocks: 40,
  access: false,
  tried: 3,
  offline: false,
  unchecked: [],
  gaps: [],
  open: [],
  left_out: null,
  renewal: null,
  ...more,
});

const gap = (more: Partial<Gap> = {}): Gap => ({
  block: "alt",
  versions: ["1.0.0"],
  ids: ["GHSA-1"],
  severity: "high",
  fixable: false,
  harmful: false,
  ...more,
});

const everything = report({
  access: true,
  gaps: [gap(), gap({ block: "b", severity: "low", fixable: true }), gap({ block: "c", severity: "unknown" }), gap({ block: "d", harmful: true })],
  open: ["Angemeldete kommen an Einträge anderer"],
  unchecked: ["mix.lock"],
  left_out: "Tests",
  renewal: { at: 9, blocks: [{ block: "x", from: "1.0.0", to: "1.0.1" }], closed: ["y", "z"] },
});

const words = (r: CareReport) =>
  [
    reportSummary(r),
    ...checkedLines(r),
    ...openPoints(r, true).flatMap((p) => [p.title, ...p.meaning]),
    ...(r.renewal ? renewalLines(r.renewal) : []),
  ].join("\n");

describe("Pflegebericht", () => {
  beforeEach(() => i18n.set("de"));

  it("sagt, dass alles in Ordnung ist, nur wenn nichts offen ist", () => {
    expect(openPoints(report(), true)).toEqual([]);
    expect(reportSummary(report())).toContain("in Ordnung");
    for (const more of [{ gaps: [gap()] }, { open: ["x"] }, { unchecked: ["mix.lock"] }, { left_out: "Tests" }]) {
      expect(reportSummary(report(more))).toBe("Ein Punkt ist noch offen.");
    }
    expect(reportSummary(everything)).toBe("7 Punkte sind noch offen.");
  });

  it("erklärt eine Lücke ohne Korrektur und was damit geschieht", () => {
    const [point] = openPoints(report({ gaps: [gap()] }), true);
    expect(point.title).toContain("alt");
    expect(point.meaning.join(" ")).toMatch(/gilt als schwer.*keine reparierte Fassung.*jeden Tag/s);
    expect(point.links).toEqual([{ label: "GHSA-1", url: "https://osv.dev/vulnerability/GHSA-1" }]);
    // Ohne Pflege von selbst wird sie auch nicht versprochen.
    const [attended] = openPoints(report({ gaps: [gap()] }), false);
    expect(attended.meaning.join(" ")).not.toContain("jeden Tag");
    const [stuck] = openPoints(report({ gaps: [gap({ fixable: true, severity: "low" })] }), true);
    expect(stuck.meaning.join(" ")).toMatch(/nicht als schwer.*Wunsch/s);
    const [harmful] = openPoints(report({ gaps: [gap({ harmful: true })] }), true);
    expect(harmful.meaning.join(" ")).toContain("nicht online");
  });

  it("unterscheidet fehlendes Netz von unlesbaren Dateien", () => {
    expect(openPoints(report({ unchecked: ["a"], offline: true }), true)[0].title).toContain("nicht abfragen");
    expect(openPoints(report({ unchecked: ["a"] }), true)[0]).toMatchObject({ detail: "a", links: [] });
  });

  it("nennt nur, was wirklich geprüft wurde", () => {
    expect(checkedLines(report({ checks: 0, tried: 0, blocks: 0 }))).toEqual(["Nachgesehen, dass keine Passwörter im Produkt stehen."]);
    expect(checkedLines(everything)).toHaveLength(5);
  });

  it("kommt in beiden Sprachen ohne Fachwörter aus", () => {
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      const text = words(everything);
      expect(text).not.toContain("careReport.");
      expect(text).not.toMatch(/paket|package|dependenc|abhängigkeit|commit|lockfile|sperrdatei|CVE|GHSA|patch/i);
      if (locale === "en") expect(text).not.toMatch(/Einträge|Lücke/);
    }
  });
});
