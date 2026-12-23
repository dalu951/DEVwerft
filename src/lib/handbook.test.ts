import { describe, expect, it } from "vitest";
import { chapters, chapterTitle, searchChapters, withoutImages } from "./handbook";
import { modules } from "./i18n/index.svelte";
import shell from "./i18n/messages/shell";

const de = chapters("de");
const en = chapters("en");
const headings = (text: string) => [...text.matchAll(/^(#+) /gm)].map((m) => m[1].length);

describe("Kapitel", () => {
  it("kommen sortiert und mit Titel", () => {
    const list = chapters("de", { "/x/de/02-b.md": "# Zwei\n", "/x/de/01-a.md": "# Eins\n\nText", "/x/en/01-a.md": "# One\n" });
    expect(list.map((c) => [c.id, c.title])).toEqual([["01-a", "Eins"], ["02-b", "Zwei"]]);
  });

  it("lassen Bilder in der App weg", () => {
    expect(withoutImages("Davor\n\n![Bild](../bilder/a.png)\n\nDanach\n")).toBe("Davor\n\nDanach\n");
    expect(de.concat(en).some((c) => c.text.includes("!["))).toBe(false);
  });

  it("ohne Überschrift bleibt der Titel leer", () => {
    expect(chapterTitle("nur Text")).toBe("");
  });

  it("finden sich über alle Suchwörter", () => {
    expect(searchChapters(de, "autopilot zeitplan").map((c) => c.id)).toContain("07-pflege");
    expect(searchChapters(de, "gibtesnichtxyz")).toEqual([]);
    expect(searchChapters(de, " ")).toHaveLength(de.length);
  });
});

describe("Handbuch bleibt vollständig", () => {
  it("Deutsch und Englisch haben dieselben Kapitel und Abschnitte", () => {
    expect(de.length).toBeGreaterThan(0);
    expect(en.map((c) => c.id)).toEqual(de.map((c) => c.id));
    for (const [i, chapter] of de.entries()) expect(headings(en[i].text), chapter.id).toEqual(headings(chapter.text));
  });

  it("jeder Bereich der Seitenleiste kommt vor", () => {
    const noArea = ["nav.label", "nav.general", "nav.allTools", "nav.simple", "nav.needsYou", "nav.agentsRunning", "nav.unsavedFiles", "nav.handbook"];
    for (const [list, texts] of [[de, shell.de], [en, shell.en]] as const) {
      const all = list.map((c) => c.text).join("\n");
      const missing = Object.entries(texts)
        .filter(([key]) => key.startsWith("nav.") && !noArea.includes(key))
        .filter(([, label]) => !all.includes(`**${label}**`))
        .map(([key]) => key);
      expect(missing).toEqual([]);
    }
  });

  it("zitierte Schaltflächen gibt es in der Oberfläche", () => {
    // Beschriftungen des Betriebssystems, nicht aus DEVwerft.
    const system = ["Programme", "Weitere Informationen", "Trotzdem ausführen", "Systemeinstellungen", "Datenschutz & Sicherheit", "Dennoch öffnen", "PowerShell", "Terminal", "More info", "Run anyway", "Privacy & Security", "Open Anyway"];
    for (const [list, locale, quote] of [[de, "de", /„([^“]+)“/g], [en, "en", /“([^”]+)”/g]] as const) {
      const texts = JSON.stringify(modules.map((m) => m[locale]));
      const unknown = list.flatMap((c) => [...c.text.matchAll(quote)].map((m) => m[1])).filter((q) => !system.includes(q) && !texts.includes(q));
      expect(unknown).toEqual([]);
    }
  });
});
