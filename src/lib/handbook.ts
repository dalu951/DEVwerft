// Das Handbuch aus docs/handbuch, in die App eingebaut und ohne Netz lesbar.
// Quelle sind dieselben Dateien wie auf GitHub, je Sprache ein Ordner.
import type { Locale } from "#lib/i18n/core";

export type Chapter = { id: string; title: string; text: string };

const files = import.meta.glob<string>("/docs/handbuch/{de,en}/*.md", { query: "?raw", import: "default", eager: true });

/** Bilder zeigt nur GitHub, die App steht ja schon daneben. */
export function withoutImages(markdown: string): string {
  return markdown.replace(/^!\[[^\]]*\]\([^)]*\)[ \t]*\r?\n(\r?\n)?/gm, "");
}

export function chapterTitle(markdown: string): string {
  return /^# (.+)$/m.exec(markdown)?.[1].trim() ?? "";
}

/** Kapitel einer Sprache in der Reihenfolge ihrer Dateinamen. */
export function chapters(locale: Locale, sources: Record<string, string> = files): Chapter[] {
  return Object.entries(sources)
    .filter(([path]) => path.includes(`/${locale}/`))
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([path, text]) => ({
      id: path.slice(path.lastIndexOf("/") + 1, -".md".length),
      title: chapterTitle(text),
      text: withoutImages(text),
    }));
}

/** Kapitel, die alle Wörter der Suche enthalten. */
export function searchChapters(list: Chapter[], query: string): Chapter[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return list.filter((c) => words.every((w) => c.text.toLowerCase().includes(w)));
}
