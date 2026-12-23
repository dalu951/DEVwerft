import { beforeEach, describe, expect, it } from "vitest";

import { i18n } from "#lib/i18n/index.svelte";
import { trialOpen, type TrialReport } from "#lib/trial";
import { barrierGroups, barrierPlaces, placeText, usableSummary, type BarrierPlace, type Usability } from "#lib/usable";

const place = (more: Partial<BarrierPlace> = {}): BarrierPlace => ({
  label: "Löschen",
  element: "button",
  selector: "#x",
  feature: null,
  dark: false,
  phone: false,
  detail: "",
  ...more,
});
const barrier = (kind: Usability["barriers"][number]["kind"], places: BarrierPlace[]) => ({ kind, rule: kind, help: "", places });
const result = (more: Partial<Usability> = {}): Usability => ({ barriers: [], unsure: [], partial: false, ...more });

beforeEach(() => i18n.set("de"));

describe("Bedienbarkeit", () => {
  it("fasst Stellen je Art zusammen", () => {
    const u = result({ barriers: [barrier("names", [place()]), barrier("contrast", [place()]), barrier("names", [place(), place()])] });
    expect(barrierPlaces(u)).toBe(4);
    expect(barrierGroups(u).map((g) => [g.kind, g.places.length])).toEqual([
      ["names", 3],
      ["contrast", 1],
    ]);
    expect(usableSummary(u)).toContain("4 Stellen");
  });

  it("verspricht nur, was gemessen wurde", () => {
    expect(usableSummary(result())).toContain("nichts gefunden");
    expect(usableSummary(result({ partial: true }))).toContain("nicht alle Seiten");
    expect(usableSummary(result({ barriers: [barrier("zoom", [place()])] }))).toContain("einer Stelle");
  });

  it("nennt Stellen so, dass man sie wiederfindet", () => {
    expect(placeText(place())).toBe("Knopf „Löschen“ (Startseite)");
    expect(placeText(place({ label: "", element: "picture", feature: "Suchen", dark: true }))).toBe(
      "Bild ohne Text (nach „Suchen“, nur im dunklen Aussehen)",
    );
    expect(placeText(place({ label: "", element: "page" }))).toBe("Die ganze Seite (Startseite)");
    i18n.set("en");
    expect(placeText(place({ phone: true }))).toBe("Button “Löschen” (start page, only on a phone)");
  });

  it("hält ein Produkt mit offenen Hürden nicht für ganz geprüft", () => {
    const report = { unseen: null, faults: [], features: [] } as unknown as TrialReport;
    expect(trialOpen({ ...report, usability: null })).toBe(false);
    expect(trialOpen({ ...report, usability: result() })).toBe(false);
    expect(trialOpen({ ...report, usability: result({ partial: true }) })).toBe(true);
    expect(trialOpen({ ...report, usability: result({ barriers: [barrier("zoom", [place()])] }) })).toBe(true);
  });
});
