// Die Bereiche der Seitenleiste, und wie Texte zu ihnen führen (ADR-0039).
//
// Die einfache Ansicht blendet die meisten Bereiche aus. Nennt ein Text dort einen davon,
// zeigt `Pointed.svelte` den Namen als Knopf. `sections.test.ts` achtet darauf.
import { t, type MessageKey } from "#lib/i18n/index.svelte";

/** Bereiche, die auf dem gewählten Projekt arbeiten. */
export const projectSections = ["Mein Produkt", "Übersicht", "Projektleitung", "Sitzungen", "Verlauf", "Prüfen", "Dateien", "Roadmap", "Ideen", "Design", "Git", "Terminal", "Automationen", "Repo-Pflege", "Gelernt"] as const;
/** Steht über allem: was in irgendeinem Projekt auf den Menschen wartet (ADR-0062). */
export const INBOX = "Wartet auf dich";
/** Bereiche für alle Projekte. */
export const globalSections = ["Neues Projekt", "Skills", "MCP-Server", "Dienste", "Modelle", "Sicherung", "Handy", "Einrichtung", "Handbuch"] as const;
export type Area = (typeof projectSections)[number] | (typeof globalSections)[number] | typeof INBOX;
export const allSections: readonly Area[] = [INBOX, ...projectSections, ...globalSections];

/** Einsteiger sehen nur, was sie brauchen. Der Posteingang steht immer da. */
export const simpleSections: readonly Area[] = [INBOX, "Mein Produkt", "Übersicht", "Design", "Sicherung", "Einrichtung", "Handbuch"];

/** „Mein Produkt“ beginnt mit der Idee, ein Projekt entsteht erst daraus. */
export const needsProject = (area: Area) => area !== "Mein Produkt" && (projectSections as readonly string[]).includes(area);

export const sectionLabel: Record<Area, MessageKey> = {
  [INBOX]: "nav.inbox",
  "Mein Produkt": "nav.product",
  Übersicht: "nav.overview",
  Projektleitung: "nav.lead",
  Sitzungen: "nav.sessions",
  Verlauf: "nav.history",
  Dateien: "nav.files",
  Prüfen: "nav.review",
  Roadmap: "nav.roadmap",
  Ideen: "nav.ideas",
  Design: "nav.design",
  Git: "nav.git",
  Terminal: "nav.terminal",
  Automationen: "nav.automations",
  "Repo-Pflege": "nav.care",
  Gelernt: "nav.learned",
  "Neues Projekt": "nav.newProject",
  Skills: "nav.skills",
  "MCP-Server": "nav.mcp",
  Dienste: "nav.forges",
  Modelle: "nav.models",
  Sicherung: "nav.backup",
  Handy: "nav.companion",
  Einrichtung: "nav.setup",
  Handbuch: "nav.handbook",
};

export interface Piece {
  text: string;
  /** Der Bereich, den dieses Stück nennt. */
  area: Area | null;
}

const escaped = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Zerlegt einen Text an den Namen von Bereichen. Als Name zählt, was in Anführungszeichen
 * oder hinter „unter“ steht, denn „Modelle“ oder „Dateien“ sind auch gewöhnliche Wörter.
 * „Terminal“ zählt überall. Ohne Lookbehind, das ältere WebKit-Fassungen nicht kennen.
 */
export function pieces(text: string, label: (area: Area) => string = (area) => t(sectionLabel[area])): Piece[] {
  const byName = new Map(allSections.map((area) => [label(area).toLowerCase(), area]));
  const names = [...allSections].map((area) => escaped(label(area))).sort((a, b) => b.length - a.length).join("|");
  const terminal = label("Terminal").replace(/^\p{L}/u, (first) => `[${first.toUpperCase()}${first.toLowerCase()}]`);
  const pattern = new RegExp(
    `([„“])(${names})(?=[“”])|((?:^|[^\\p{L}])(?:[Uu]nter|[Uu]nder) )(${names})(?![\\p{L}-])|(^|[^\\p{L}-])(${terminal})(?![\\p{L}-])`,
    "gu",
  );
  const found: Piece[] = [];
  let end = 0;
  for (const match of text.matchAll(pattern)) {
    const before = match[1] ?? match[3] ?? match[5];
    const name = match[2] ?? match[4] ?? match[6];
    const start = match.index + before.length;
    if (start > end) found.push({ text: text.slice(end, start), area: null });
    found.push({ text: name, area: byName.get(name.toLowerCase()) ?? null });
    end = start + name.length;
  }
  if (end < text.length) found.push({ text: text.slice(end), area: null });
  return found;
}

interface Guide {
  go: (area: Area) => void;
  /** Lässt sich der Bereich gerade öffnen? Manche brauchen ein Projekt. */
  reaches: (area: Area) => boolean;
}

/** Wechselt den Bereich. Am Handy gibt es keine Bereiche, dort bleibt der Text ein Text. */
class Navigation {
  #guide: Guide | null = null;

  attach(guide: Guide): () => void {
    this.#guide = guide;
    return () => {
      if (this.#guide === guide) this.#guide = null;
    };
  }

  reaches = (area: Area) => this.#guide?.reaches(area) ?? false;
  go = (area: Area) => this.#guide?.go(area);
}

export const navigation = new Navigation();
