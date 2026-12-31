import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: class {} }));

import { examplesOf, GROUPS } from "#lib/examples";
import list from "#lib/exampleIdeas.json";
import { i18n, type Locale } from "#lib/i18n/index.svelte";
import { nameProblem } from "#lib/project";

const NAMES: Record<Locale, string[]> = {
  de: ["Gemeinsame Einkaufsliste", "Rezeptbuch", "Aufgabenplan", "Haushaltsbuch", "Mitgliederliste", "Helferplan", "Ausleihliste", "Kassenbuch", "Kundenkartei", "Lagerliste", "Auftragsliste", "Stundenzettel"],
  en: ["Shared shopping list", "Recipe book", "Chore plan", "Household budget", "Member list", "Helper plan", "Lending list", "Cash book", "Customer file", "Stock list", "Job list", "Time sheet"],
};

/** Was kein Baustein kann. Kommt einer dazu, darf das Wort hier weg. */
const BEYOND = /foto|photo|bilder|picture|e-?mail|sms|whatsapp|push|erinner|remind|benachrichtig|notif|bezahlen mit|paypal|karte\b|\bmap\b|kalender|calendar|import|excel/i;

afterEach(() => i18n.set("de"));

describe.each(["de", "en"] as const)("Beispielideen (%s)", (locale) => {
  it("sind zwölf, vier je Gruppe, mit brauchbarem Namen", () => {
    i18n.set(locale);
    const all = GROUPS.map(examplesOf);
    expect(all.map((g) => g.length)).toEqual([4, 4, 4]);
    expect(all.flat().map((e) => e.name)).toEqual(NAMES[locale]);
    expect(all.flat().map((e) => nameProblem(e.name)).filter(Boolean)).toEqual([]);
  });

  it("versprechen nur, was ihr Baustein kann, und sagen, wer es benutzt", () => {
    i18n.set(locale);
    // „Anmeldung“ ist für mehrere, „Daten“ für einen Menschen an diesem Rechner.
    const alone = { de: /an diesem Rechner/, en: /on this computer/ }[locale];
    for (const { id, text } of GROUPS.flatMap(examplesOf)) {
      expect(text, id).not.toMatch(BEYOND);
      expect(alone.test(text), id).toBe(list.find((e) => e.id === id)?.storage === "data");
    }
  });
});
