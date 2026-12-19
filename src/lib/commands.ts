// Befehle für die Befehlspalette (Strg/⌘+K): Suche und zuletzt genutzte Befehle.

export interface Command {
  id: string;
  title: string;
  /** Überschrift der Gruppe, z. B. „Gehe zu“ oder „Projekte“. */
  group: string;
  /** Weitere Suchbegriffe, z. B. die Bezeichnung in der anderen Sprache. */
  keywords?: string[];
  /** Kurzer Zusatz rechts, z. B. ein Pfad. */
  hint?: string;
  run: () => unknown;
}

const fold = (s: string) =>
  s
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/ß/g, "ss");

/**
 * Bewertet, wie gut `query` zu `text` passt (höher ist besser), `null` heißt
 * gar nicht. Alle Zeichen der Anfrage müssen in Reihenfolge vorkommen; Treffer
 * am Wortanfang und zusammenhängende Treffer zählen mehr.
 */
export function score(query: string, text: string): number | null {
  const q = fold(query.trim());
  if (!q) return 0;
  const t = fold(text);
  const direct = t.indexOf(q);
  if (direct >= 0) {
    const wordStart = direct === 0 || /[\s\-/_.]/.test(t[direct - 1]);
    return 1000 - direct + (wordStart ? 500 : 0) - t.length / 100;
  }
  let total = 0;
  let pos = -1;
  let run = 0;
  for (const ch of q) {
    if (ch === " ") continue;
    const next = t.indexOf(ch, pos + 1);
    if (next < 0) return null;
    run = next === pos + 1 ? run + 1 : 0;
    const wordStart = next === 0 || /[\s\-/_.]/.test(t[next - 1]);
    total += 1 + run * 2 + (wordStart ? 4 : 0) - (next - pos - 1) * 0.1;
    pos = next;
  }
  return total;
}

/**
 * Sucht passende Befehle. Ohne Anfrage kommen zuletzt genutzte zuerst, dann
 * alle übrigen in ihrer Reihenfolge.
 */
export function search(commands: Command[], query: string, recent: string[] = []): Command[] {
  if (!query.trim()) {
    const rank = (c: Command) => {
      const i = recent.indexOf(c.id);
      return i < 0 ? recent.length : i;
    };
    return commands
      .map((c, i) => ({ c, i }))
      .sort((a, b) => rank(a.c) - rank(b.c) || a.i - b.i)
      .map(({ c }) => c);
  }
  const scored: { c: Command; s: number; i: number }[] = [];
  commands.forEach((c, i) => {
    const candidates = [c.title, ...(c.keywords ?? []), `${c.group} ${c.title}`];
    let best: number | null = null;
    for (const text of candidates) {
      const s = score(query, text);
      if (s !== null && (best === null || s > best)) best = s;
    }
    if (best !== null) scored.push({ c, s: best + (recent.includes(c.id) ? 50 : 0), i });
  });
  return scored.sort((a, b) => b.s - a.s || a.i - b.i).map(({ c }) => c);
}

export const RECENT_KEY = "devwerft.palette.recent";
const RECENT_MAX = 8;

/** Setzt `id` an die Spitze der zuletzt genutzten Befehle. */
export function remember(recent: string[], id: string): string[] {
  return [id, ...recent.filter((r) => r !== id)].slice(0, RECENT_MAX);
}

export function loadRecent(): string[] {
  try {
    const raw = JSON.parse(globalThis.localStorage?.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(raw) ? raw.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function saveRecent(recent: string[]) {
  globalThis.localStorage?.setItem(RECENT_KEY, JSON.stringify(recent));
}

/** Öffnet die Palette? Strg+K / ⌘+K und Strg+Umschalt+P. */
export function isPaletteShortcut(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">): boolean {
  if (e.altKey) return false;
  const mod = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  return mod && ((key === "k" && !e.shiftKey) || (key === "p" && e.shiftKey));
}
