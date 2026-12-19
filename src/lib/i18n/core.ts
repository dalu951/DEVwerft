// Reine Hilfsfunktionen der Übersetzung, ohne Svelte-Zustand (testbar).

export const LOCALES = ["de", "en"] as const;
export type Locale = (typeof LOCALES)[number];
export const DEFAULT_LOCALE: Locale = "de";
export const LOCALE_KEY = "devwerft.locale";

/** Ein Text oder eine Pluralform (`one`/`other`, optional `zero`). */
export type Message = string | { zero?: string; one: string; other: string };
export type Params = Record<string, string | number>;

/**
 * Legt die Texte eines Bereichs an. Die englischen Texte müssen dieselben
 * Schlüssel haben wie die deutschen, sonst meldet TypeScript einen Fehler.
 */
export function defineMessages<const D extends Record<string, Message>>(m: {
  de: D;
  en: { [K in keyof D]: D[K] extends string ? string : Exclude<Message, string> };
}) {
  return m;
}

/** Wählt die Sprache aus einer gespeicherten Wahl oder der Systemsprache. */
export function detectLocale(stored: string | null | undefined, languages: readonly string[] = []): Locale {
  if (stored && (LOCALES as readonly string[]).includes(stored)) return stored as Locale;
  for (const lang of languages) {
    const base = lang.toLowerCase().split("-")[0];
    if ((LOCALES as readonly string[]).includes(base)) return base as Locale;
  }
  return DEFAULT_LOCALE;
}

/** Ersetzt `{name}` durch Werte; unbekannte Platzhalter bleiben stehen. */
export function interpolate(text: string, params: Params = {}, locale: Locale = DEFAULT_LOCALE): string {
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const value = params[name];
    if (value === undefined) return whole;
    return typeof value === "number" ? value.toLocaleString(locale) : value;
  });
}

/** Löst einen Text samt Pluralform auf. Für Pluralformen zählt `params.count`. */
export function render(message: Message, params: Params = {}, locale: Locale = DEFAULT_LOCALE): string {
  if (typeof message === "string") return interpolate(message, params, locale);
  const count = Number(params.count ?? 0);
  if (count === 0 && message.zero !== undefined) return interpolate(message.zero, params, locale);
  const form = new Intl.PluralRules(locale).select(count) === "one" ? message.one : message.other;
  return interpolate(form, params, locale);
}

/** Alle Platzhalternamen eines Textes, sortiert (für den Abgleich zwischen Sprachen). */
export function placeholders(message: Message): string[] {
  const texts = typeof message === "string" ? [message] : Object.values(message);
  const names = new Set<string>();
  for (const text of texts) for (const m of text.matchAll(/\{(\w+)\}/g)) names.add(m[1]);
  return [...names].sort();
}
