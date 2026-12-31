import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));

import { i18n } from "#lib/i18n/index.svelte";
import { nowText, readyText, type Journey, type JourneyState } from "#lib/journey";
import {
  doneSteps,
  failureText,
  featureState,
  keptText,
  lookChanges,
  stepText,
  trialApi,
  trialOpen,
  trialSummary,
  weightText,
  type TrialFeature,
  type TrialReport,
  type TrialStep,
} from "#lib/trial";

const feature = (more: Partial<TrialFeature> = {}): TrialFeature => ({
  feature: "Eintragen",
  route: { feature: "Eintragen", steps: [{ do: "expect", text: "Milch" }] },
  failure: null,
  skip: null,
  before: null,
  after: null,
  ...more,
});
const failure = { step: 2, kind: "not-shown", what: "Milch", detail: "" } as const;
const report = (more: Partial<TrialReport> = {}): TrialReport => ({
  at: 1,
  commit: "c",
  unseen: null,
  faults: [],
  pictures: [],
  features: [feature()],
  ...more,
});

beforeEach(() => {
  i18n.set("de");
  invoke.mockReset().mockResolvedValue(null);
});

describe("Probelauf", () => {
  it("zeigt vorher und nachher, sobald das Produkt fertig ist", () => {
    const shot = (view: "computer" | "phone", picture: string) => ({ view, picture });
    const changed = report({
      shots: [shot("computer", "start-computer.png"), shot("phone", "start-handy.png")],
      earlier: [shot("phone", "start-handy-7.png")],
      changed: ["computer", "phone"],
      settled: true,
    });
    expect(lookChanges(changed)).toEqual([{ view: "phone", before: "start-handy-7.png", now: "start-handy.png" }]);
    expect(lookChanges({ ...changed, settled: false })).toEqual([]);
    // Berichte aus älteren Fassungen kennen das noch nicht.
    expect(lookChanges(report())).toEqual([]);
    expect(trialOpen(changed)).toBe(false);
    expect(trialOpen(report({ faults: [{ kind: "overlap", detail: "" }] }))).toBe(true);
  });

  it("nennt Größe und Ladezeit der Startseite", () => {
    const weigh = (bytes: number, millis: number | null, endless = false) => ({ bytes, millis, endless });
    expect(weightText(report())).toBeNull();
    const now = "Am Handy lädt die Startseite 300 KB. Bei langsamem Netz dauert das etwa 2,3 s.";
    expect(weightText(report({ weight: weigh(300_000, 2340) }))).toBe(now);
    // Kleine Unterschiede und reine Zeitunterschiede sind keine Nachricht.
    expect(weightText(report({ weight: weigh(300_000, 2340), weighed: weigh(290_000, 9000) }))).toBe(now);
    const heavy = report({ weight: weigh(8_300_000, null, true), weighed: weigh(300_000, 2000) });
    expect(weightText(heavy)).toBe(
      "Am Handy lädt die Startseite 8,3 MB. Bei langsamem Netz dauert das länger als 20 s. Zuvor waren es 300 KB.",
    );
    expect(weightText(report({ weight: weigh(1_000, null) }))).toBe("Am Handy lädt die Startseite 1 KB.");
    expect(weightText({ ...heavy, unseen: { reason: "no-browser" } })).toBeNull();
    expect(trialOpen(report({ faults: [{ kind: "heavy", detail: "" }] }))).toBe(true);
    i18n.set("en");
    expect(weightText(heavy)).toContain("8.3 MB. On a slow connection that takes more than 20 s. Before, it was 300 KB.");
  });

  it("fasst das Ergebnis ehrlich zusammen", () => {
    const fails = feature({ failure });
    const skipped = feature({ route: null, skip: "Verschickt E-Mails." });
    const untried = feature({ route: null });
    expect([feature(), fails, skipped, untried].map(featureState)).toEqual(["works", "fails", "skipped", "untried"]);
    expect(trialSummary(report())).toContain("hat im Browser geklappt");
    expect(trialSummary(report({ features: [feature(), feature()] }))).toContain("Alle 2");
    expect(trialSummary(report({ features: [feature(), fails] }))).toContain("1 von 2");
    expect(trialSummary(report({ features: [fails] }))).toContain("0 von 1");
    expect(trialSummary(report({ features: [untried] }))).toContain("Startseite");
    expect(trialSummary(report({ faults: [{ kind: "blank", detail: "" }], features: [untried] }))).toBe(
      "So lässt sich dein Produkt noch nicht benutzen.",
    );
    expect(trialSummary(report({ unseen: { reason: "no-browser" } }))).toContain("fehlt ein passender Browser");
  });

  it("sagt, was für aufgehobene Klickwege gilt", () => {
    expect(keptText(feature())).toBeNull();
    expect(keptText(feature({ kept: true }))).toContain("nach jeder Änderung");
    expect(keptText(feature({ kept: true, failure }))).toContain("als Wunsch");
    expect(keptText(feature({ kept: true, route: null }))).toBeNull();
  });

  it("sagt nur „alles geprüft“, wenn nichts offen ist", () => {
    const text = (trial: TrialReport | null) => readyText({ log: [], trial } as unknown as Journey);
    const all = "Alles ist geprüft";
    expect(text(null)).toContain(all);
    // Manche Abos erlauben keine Arbeit ohne Aufsicht, also gibt es keine tägliche Pflege.
    const attended = readyText({ log: [], trial: null }, false);
    expect(attended).toContain(all);
    expect(attended).not.toContain("jeden Tag");
    expect(text(report({ features: [feature({ route: null, skip: "x" })] }))).toContain(all);
    expect(text(report({ unseen: { reason: "no-page" } }))).toContain(all);
    for (const open of [
      report({ unseen: { reason: "no-browser" } }),
      report({ faults: [{ kind: "phone", detail: "" }] }),
      report({ features: [feature({ failure })] }),
    ]) {
      expect(trialOpen(open)).toBe(true);
      expect(text(open)).toContain("offen geblieben");
    }
  });

  it("beschreibt Schritte in Alltagssprache, in beiden Sprachen", () => {
    const steps: TrialStep[] = [
      { do: "click", on: "Neu" },
      { do: "click", on: "css:.x" },
      { do: "type", on: "Name", text: "Milch" },
      { do: "choose", on: "Laden", text: "Markt" },
      { do: "press", key: "Enter" },
      { do: "reload" },
      { do: "expect", text: "Milch" },
      { do: "gone", text: "Milch" },
    ];
    expect(steps.map(stepText)).toEqual([
      "„Neu“ angeklickt",
      "ein Element angeklickt",
      "In „Name“ „Milch“ eingetragen",
      "Bei „Laden“ „Markt“ ausgewählt",
      "Taste Enter gedrückt",
      "Seite neu geladen",
      "„Milch“ ist zu sehen",
      "„Milch“ ist verschwunden",
    ]);
    expect(failureText(failure)).toBe("Bei Schritt 2 ist „Milch“ nicht erschienen.");
    i18n.set("en");
    expect(stepText(steps[0])).toBe("Clicked “Neu”");
  });

  it("nennt nur Schritte, die wirklich geklappt haben", () => {
    const steps: TrialStep[] = [
      { do: "click", on: "Neu" },
      { do: "expect", text: "Milch" },
    ];
    const route = { feature: "Eintragen", steps };
    expect(doneSteps(feature({ route }))).toEqual(steps);
    expect(doneSteps(feature({ route, failure }))).toEqual([steps[0]]);
    expect(doneSteps(feature({ route, failure: { ...failure, kind: "proves-nothing" } }))).toEqual([]);
    expect(doneSteps(feature({ route: null }))).toEqual([]);
  });

  it("zeigt, dass gerade ausprobiert wird, und ruft die Befehle auf", async () => {
    const view = { journey: { stage: "check" }, live: { tool: "browser", task: null } } as unknown as JourneyState;
    expect(nowText(view)).toContain("im Browser");
    await trialApi.picture("/p", "a.png");
    await trialApi.browser();
    await trialApi.fetchBrowser();
    expect(invoke.mock.calls.map((c) => c[0])).toEqual(["journey_picture", "journey_browser", "journey_fetch_browser"]);
  });
});
