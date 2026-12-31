import { beforeEach, describe, expect, it, vi } from "vitest";
import { LOCALES, i18n, modules, t } from "#lib/i18n/index.svelte";
import { INBOX, allEntries, allSections, entryOf, landing, navigation, needsProject, pieces, sectionLabel, simpleSections, type Area } from "#lib/sections";

const names = (text: string) => pieces(text).flatMap((p) => p.area ?? []);

beforeEach(() => i18n.set("de"));

describe("Einträge der Seitenleiste (ADR-0115)", () => {
  it("bleiben übersichtlich", () => {
    expect(allEntries.length).toBeLessThanOrEqual(14);
    for (const locale of LOCALES) {
      i18n.set(locale);
      const labels = allEntries.map((entry) => t(entry.label));
      expect(new Set(labels).size, locale).toBe(labels.length);
    }
  });

  it("führen zu jedem Bereich, und zwar genau einmal", () => {
    const listed = allEntries.flatMap((entry) => entry.areas);
    expect([...listed].sort()).toEqual(allSections.filter((area) => area !== "Neues Projekt").sort());
    expect(entryOf("Git")?.areas).toEqual(["Dateien", "Prüfen", "Git", "Terminal"]);
    expect(entryOf(INBOX)?.areas).toEqual([INBOX]);
    expect(entryOf("Neues Projekt")).toBeNull();
  });

  it("stehen in der einfachen Ansicht ohne Reiter da", () => {
    for (const area of simpleSections) expect(entryOf(area)?.areas).toEqual([area]);
  });

  it("öffnen den zuletzt gezeigten Bereich, sonst den ersten erreichbaren", () => {
    const code = entryOf("Git")!;
    const agents = entryOf("Gelernt")!;
    const always = () => true;
    expect(landing(code, undefined, always)).toBe("Dateien");
    expect(landing(code, "Git", always)).toBe("Git");
    expect(landing(code, "Modelle", always)).toBe("Dateien");
    // „Gelernt“ braucht ein Projekt, die übrigen Reiter nicht.
    expect(landing(agents, "Gelernt", (area) => !needsProject(area))).toBe("Modelle");
    expect(landing(code, undefined, () => false)).toBe("Dateien");
  });
});

describe("Namen von Bereichen in Texten", () => {
  it("erkennt sie in Anführungszeichen und hinter „unter“", () => {
    expect(pieces("Prüfe das Konto unter „Dienste“ oder deinen SSH-Schlüssel.")).toEqual([
      { text: "Prüfe das Konto unter „", area: null },
      { text: "Dienste", area: "Dienste" },
      { text: "“ oder deinen SSH-Schlüssel.", area: null },
    ]);
    expect(names("Unter Modelle, Verbrauch, und unter Git")).toEqual(["Modelle", "Git"]);
    expect(names("Führe im Terminal einmal „claude auth login“ aus.")).toEqual(["Terminal"]);
    expect(names("Terminal")).toEqual(["Terminal"]);
  });

  it("lässt gewöhnliche Wörter in Ruhe", () => {
    for (const text of ["Andere Modelle ansehen", "Offene Terminals", "Diese Dateien fehlen", "unter Git-Diensten", "„git“ fehlt", "„Deine Modelle“", ""]) {
      expect(names(text), text).toEqual([]);
    }
    expect(pieces("Alles gut.")).toEqual([{ text: "Alles gut.", area: null }]);
  });

  it("kennt die Namen in jeder Sprache", () => {
    i18n.set("en");
    expect(names("Check the account under “Services”, or once in the terminal.")).toEqual(["Dienste", "Terminal"]);
    for (const locale of LOCALES) {
      i18n.set(locale);
      for (const area of allSections) expect(names(`„${t(sectionLabel[area])}“`), `${locale}: ${area}`).toEqual([area]);
    }
  });

  it("führt nur dorthin, wo sich gerade etwas öffnen lässt", () => {
    expect(navigation.reaches("Modelle")).toBe(false);
    navigation.go("Modelle");
    const go = vi.fn();
    const detach = navigation.attach({ go, reaches: (area) => !needsProject(area) });
    expect(navigation.reaches("Modelle")).toBe(true);
    expect(navigation.reaches("Mein Produkt")).toBe(true);
    expect(navigation.reaches("Terminal")).toBe(false);
    navigation.go("Modelle");
    expect(go).toHaveBeenCalledExactlyOnceWith("Modelle");
    detach();
    expect(navigation.reaches("Modelle")).toBe(false);
  });
});

// Ab hier: Kein Text der einfachen Ansicht nennt einen ausgeblendeten Bereich, ohne dorthin zu führen.

const PAGE = "../routes/+page.svelte";
/** Quelltexte, benannt nach ihrem Ort in `src/lib`. */
const SOURCES: Record<string, string> = Object.fromEntries(
  Object.entries({
    ...import.meta.glob<string>("./**/*.{svelte,ts}", { query: "?raw", import: "default", eager: true }),
    ...import.meta.glob<string>("../routes/+page.svelte", { query: "?raw", import: "default", eager: true }),
  }).map(([file, source]) => [file.replace(/^\.\//, ""), source]),
);
const hidden = (area: Area | null) => area !== null && !simpleSections.includes(area);

/** Texte, neben denen ein eigener Knopf oder eine Funktion dorthin führt. */
const BESIDE: Record<string, { file: string; leads: string }> = {
  "mirror.noAccounts": { file: "components/backup/MirrorPanel.svelte", leads: 'onNavigate("Dienste")' },
  "toolbox.way.ownText": { file: "components/StartCard.svelte", leads: "onclick={onModels}" },
  "toolbox.ownReady": { file: "components/StartCard.svelte", leads: "onclick={onModels}" },
  "logins.barred.model": { file: "components/AccountNote.svelte", leads: "<Pointed text={barredText(" },
  "speech.error.recognition": { file: "components/Dictate.svelte", leads: "<Pointed text={error}" },
  "damaged.area.learning": { file: "components/DamagedNotice.svelte", leads: "<Pointed text={areaOf(" },
  "damaged.area.notes": { file: "components/DamagedNotice.svelte", leads: "<Pointed text={areaOf(" },
  // Der Schlüssel entsteht dort zusammengesetzt, der ganze Text steht in `Pointed`.
  "journey.need.agentOther": { file: "components/journey/NeedCard.svelte", leads: "<Pointed {text}" },
  "deps.committed": { file: "components/care/DepsCare.svelte", leads: "<Pointed text={notice}" },
  "rewind.commits": { file: "components/RewindDialog.svelte", leads: "<Pointed text={caution}" },
  "journey.openSlow": { file: "components/journey/Product.svelte", leads: "<Pointed text={hint}" },
};

/** Diese Texte meinen nicht den Bereich oder stehen in ihm. */
const NO_LINK = [
  /^terminal\./, // im Bereich „Terminal“ selbst
  /^archive\.(tabTerminal|terminal)/, // das Terminal des Rechners
  /^automations\.limitsHint$/, // mitten im Formular, ein Klick verlöre die Eingaben. Der Text nennt Eintrag und Reiter.
];

function imports(source: string): string[] {
  return [...source.matchAll(/(?:from\s+|import\(\s*|import\s+)["'](?:#lib|\.)\/([^"']+)["']/g)].flatMap(
    (m) => [m[1], `${m[1]}.ts`].find((file) => file in SOURCES) ?? [],
  );
}

/** Alles, was die einfache Ansicht zeigen kann: der Rahmen und ihre Bereiche, samt Bausteinen. */
function simpleFiles(): Map<string, string> {
  const page = SOURCES[PAGE];
  // Jeder Zweig der Seite lädt seinen Bereich selbst.
  const [frame, ...branches] = page.split(/\{(?:#if|:else if) active === /);
  const shown = branches.filter((b) => {
    const area = b.startsWith("INBOX") ? "Wartet auf dich" : b.match(/^"([^"]+)"/)?.[1];
    return simpleSections.includes(area as Area);
  });
  const queue = imports([frame, ...shown].join("\n"));
  const found = new Map([[PAGE, page]]);
  for (let file = queue.pop(); file; file = queue.pop()) {
    if (found.has(file) || file.startsWith("i18n/")) continue;
    found.set(file, SOURCES[file]);
    queue.push(...imports(found.get(file)!));
  }
  return found;
}

const files = simpleFiles();

/** Schlüssel, deren Text in irgendeiner Sprache einen ausgeblendeten Bereich nennt. */
function telling(sought: (area: Area | null) => boolean = hidden): string[] {
  const keys = new Set<string>();
  for (const locale of LOCALES) {
    i18n.set(locale);
    for (const m of modules) {
      for (const [key, message] of Object.entries(m[locale])) {
        const texts = typeof message === "string" ? [message] : Object.values(message as Record<string, string>);
        if (!key.startsWith("nav.") && texts.some((text) => pieces(text).some((p) => sought(p.area)))) keys.add(key);
      }
    }
  }
  return [...keys];
}

/** Stellen, an denen ein Schlüssel steht, auch zusammengesetzt wie `journey.need.${…}`. */
function places(source: string, key: string): number[] {
  const literal = [...source.matchAll(new RegExp(`["'\`]${key.replaceAll(".", "\\.")}["'\`]`, "g"))];
  const built = [...source.matchAll(/`([\w.-]+\.)\$\{[^}]*\}([\w.-]*)`/g)].filter(
    (m) => key.startsWith(m[1]) && key.endsWith(m[2]) && !key.slice(m[1].length, key.length - m[2].length).includes("."),
  );
  return [...literal, ...built].map((m) => m.index);
}

/** Steht die Stelle in `<Pointed text={…} />`? */
const pointed = (source: string, at: number) => source.lastIndexOf("<Pointed ", at) > source.lastIndexOf("/>", at);

describe("Einfache Ansicht ohne Sackgassen", () => {
  it("findet ihre Bausteine", () => {
    const list = [...files.keys()];
    for (const file of ["components/journey/NeedCard.svelte", "components/Onboarding.svelte", "Setup.svelte", "components/BudgetDialog.svelte", "components/InboxView.svelte", "speech.ts"]) {
      expect(list).toContain(file);
    }
    for (const file of ["components/ModelsView.svelte", "components/TerminalView.svelte", "Sessions.svelte"]) expect(list).not.toContain(file);
  });

  it("führt von jedem genannten Bereich dorthin", () => {
    const dead: string[] = [];
    for (const key of telling()) {
      for (const [file, source] of files) {
        for (const at of places(source, key)) {
          const beside = BESIDE[key];
          if (pointed(source, at) || (beside && files.get(beside.file)?.includes(beside.leads))) continue;
          dead.push(`${file}: ${key}`);
        }
      }
    }
    expect(dead, "Mit <Pointed text={…} /> anzeigen, dann führt der Name zum Bereich").toEqual([]);
  });

  it("führt auch in der vollen Ansicht zu Bereichen, die dort nur ein Reiter sind", () => {
    const tucked = (area: Area | null) => area !== null && t(entryOf(area)?.label ?? "nav.label") !== t(sectionLabel[area]);
    const dead: string[] = [];
    for (const key of telling(tucked).filter((key) => !NO_LINK.some((own) => own.test(key)))) {
      for (const [file, source] of Object.entries(SOURCES)) {
        // Am Handy gibt es keine Bereiche.
        if (file.startsWith("i18n/") || file.startsWith("components/companion/") || file.endsWith(".test.ts")) continue;
        for (const at of places(source, key)) {
          const beside = BESIDE[key];
          if (pointed(source, at) || (beside && SOURCES[beside.file].includes(beside.leads))) continue;
          dead.push(`${file}: ${key}`);
        }
      }
    }
    expect(dead, "Mit <Pointed text={…} /> anzeigen, dann führt der Name zum Bereich").toEqual([]);
  });

  it("zeigt Fehler in jedem Bereich so, dass genannte Bereiche erreichbar sind", () => {
    const dead = Object.entries(SOURCES).flatMap(([file, source]) => {
      if (!file.endsWith(".svelte") || file.startsWith("components/companion/")) return [];
      const markup = source.slice(source.indexOf("</script>")).replace(/<style>[\s\S]*/, "");
      return [...markup.matchAll(/role="alert"[^>]*>\s*\{(?![#@:/]|t\()[^}]*\}/g)].map((m) => `${file}: ${m[0]}`);
    });
    expect(dead, "Mit <Pointed text={…} /> anzeigen, dann führt der Name zum Bereich").toEqual([]);
  });

  it("zeigt Meldungen des Kerns so, dass genannte Bereiche erreichbar sind", () => {
    const dead = [...files].flatMap(([file, source]) => {
      if (!file.endsWith(".svelte")) return [];
      const markup = source.slice(source.indexOf("</script>")).replace(/<style>[\s\S]*/, "");
      return [...markup.matchAll(/(?:role="alert"|class="err")[^>]*>\s*\{(?![#@:/]|t\()[^}]*\}|(?<![=\w"])\{(?![#@:/])[^{}]*\bsaid\([^{}]*\}/g)]
        .filter((m) => !pointed(markup, m.index))
        .map((m) => `${file}: ${m[0]}`);
    });
    expect(dead, "Mit <Pointed text={…} /> anzeigen").toEqual([]);
  });

  it("nennt nichts empfohlen, was nicht vorausgewählt ist", () => {
    const boxes = [...files].flatMap(([, source]) =>
      [...source.matchAll(/<input type="checkbox"[\s\S]*?<\/label>/g)].flatMap((m) => [...m[0].matchAll(/t\("([\w.-]+)"\)/g)].map((k) => k[1])),
    );
    expect(boxes).toContain("onboarding.agents.checks");
    for (const locale of LOCALES) {
      i18n.set(locale);
      for (const key of boxes) expect(t(key as Parameters<typeof t>[0]), key).not.toMatch(/empfohlen|recommended/i);
    }
  });
});
