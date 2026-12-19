import { describe, expect, it } from "vitest";
import { placeholders } from "./core";
import { i18n, modules, t } from "./index.svelte";

describe("Texte", () => {
  it("haben in jeder Sprache dieselben Platzhalter und sind nicht leer", () => {
    const problems: string[] = [];
    for (const m of modules) {
      for (const [key, de] of Object.entries(m.de)) {
        const en = (m.en as Record<string, typeof de>)[key];
        if (!en || (typeof en === "string" && !en.trim())) problems.push(`${key}: Englisch fehlt`);
        else if (placeholders(de).join() !== placeholders(en).join()) problems.push(`${key}: Platzhalter weichen ab`);
      }
    }
    expect(problems).toEqual([]);
  });

  it("haben keine doppelten Schlüssel über Bereiche hinweg", () => {
    const seen = new Set<string>();
    const dupes = modules.flatMap((m) => Object.keys(m.de)).filter((k) => (seen.has(k) ? true : (seen.add(k), false)));
    expect(dupes).toEqual([]);
  });

  it("wechseln mit der Sprache", () => {
    i18n.set("en");
    expect(t("nav.overview")).toBe("Overview");
    i18n.set("de");
    expect(t("nav.overview")).toBe("Übersicht");
  });
});
