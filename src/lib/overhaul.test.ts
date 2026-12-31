import { afterEach, describe, expect, it } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import { price, reason, stageText, versions, type Guess, type OverhaulStage } from "#lib/overhaul";

const jump = { name: "react", current: "17.0.2", target: "19.1.0" };
const guess = (more: Partial<Guess>): Guess => ({ billing: "usage", minutes: { from: 20, to: 60 }, cents: { from: 200, to: 600 }, ...more });

describe("Große Umstellungen", () => {
  afterEach(() => i18n.set("de"));

  it("nennt nur die Zahl, auf die es ankommt", () => {
    expect(versions(jump)).toEqual({ from: "17", to: "19" });
    expect(versions({ name: "a", current: "0.3.1", target: "0.9.0" })).toEqual({ from: "0.3.1", to: "0.9.0" });
  });

  it("sagt, ob es eilt", () => {
    const offer = { jump, holes: [] as string[], guess: null, at: 0 };
    expect(reason(offer)).toContain("Es eilt nicht");
    expect(reason({ ...offer, holes: ["GHSA-1"] })).toContain("Sicherheitslücke");
  });

  it("nennt Dollar nur, wenn sie zählen", () => {
    expect(price(guess({})).join(" ")).toMatch(/20 Min\. bis 1 Std\..*2.*\$.*6/);
    expect(price(guess({ billing: "unknown" }))[1]).toContain("Abo");
    expect(price(guess({ billing: "plan" })).join(" ")).not.toContain("$");
    expect(price(guess({ billing: "own" })).join(" ")).not.toContain("$");
    expect(price(guess({ cents: null }))[1]).toContain("noch nicht schätzen");
  });

  it("hat für jeden Abschnitt einen Satz", () => {
    const stages: OverhaulStage[] = ["setting-up", "baseline", "reading", "planning", "raising", "changing", "checking", "fixing", "leftovers"];
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      for (const stage of stages) expect(stageText(stage)).not.toContain("overhaul.");
    }
  });
});
