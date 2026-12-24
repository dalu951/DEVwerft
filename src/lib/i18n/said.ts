// Meldungen aus dem Rust-Kern übersetzen (ADR-0089), ohne Svelte-Zustand (testbar).
//
// Der Kern meldet sich auf Deutsch. Der deutsche Satz mit seinen Platzhaltern ist der
// Schlüssel, `core/<bereich>.ts` hält die englische Fassung bereit.

type Entry = { pieces: string[]; names: string[]; to: string; weight: number };

const PLACEHOLDER = /\{(\w*)(?::[^{}]*)?\}/g;
/** Tiefer ineinander stecken Meldungen nicht („Es ist nichts geändert. Git-Fehler: …“). */
const DEPTH = 5;
/** Muster mit weniger festem Text passen zu leicht auf fremde Sätze. */
const SHORT = 9;

/** Zerlegt einen Satz in feste Stücke und Namen; `{}` zählt wie in Rust ab 0. */
export function parseTemplate(template: string): { pieces: string[]; names: string[] } {
  const pieces: string[] = [];
  const names: string[] = [];
  let end = 0;
  let next = 0;
  for (const match of template.matchAll(PLACEHOLDER)) {
    pieces.push(template.slice(end, match.index));
    names.push(match[1] || String(next++));
    end = match.index + match[0].length;
  }
  pieces.push(template.slice(end));
  return { pieces, names };
}

/** Die Werte der Platzhalter oder `null`, wenn der Text nicht zum Satz passt. */
function match(entry: Entry, text: string): Record<string, string> | null {
  const { pieces, names } = entry;
  if (names.length === 0) return text === pieces[0] ? {} : null;
  const last = pieces[pieces.length - 1];
  const stop = text.length - last.length;
  if (!text.startsWith(pieces[0]) || !text.endsWith(last) || stop < pieces[0].length) return null;
  const values: Record<string, string> = {};
  let at = pieces[0].length;
  for (let i = 0; i < names.length; i++) {
    const until = i === names.length - 1 ? stop : text.indexOf(pieces[i + 1], at);
    if (until < at || until > stop) return null;
    const value = text.slice(at, until);
    if ((values[names[i]] ??= value) !== value) return null;
    at = until + pieces[i + 1].length;
  }
  return values;
}

/**
 * Rohe Systemmeldungen wie „No such file or directory (os error 2)“ helfen niemandem.
 * Bekannte bekommen einen Satz, bei den anderen fällt nur die Nummer weg (ADR-0104).
 */
export function plain(text: string, phrase: (key: SystemError) => string): string {
  if (!text.includes("(os error ")) return text;
  for (const [english, key] of Object.entries(SYSTEM_ERRORS)) {
    text = text.replaceAll(new RegExp(`${english} \\(os error -?\\d+\\)`, "g"), () => phrase(key));
  }
  return text.replaceAll(/ ?\(os error -?\d+\)/g, "");
}

const SYSTEM_ERRORS = {
  "No such file or directory": "system.missing",
  "Permission denied": "system.denied",
  "Operation not permitted": "system.denied",
  "Read-only file system": "system.denied",
  "No space left on device": "system.full",
  "Connection refused": "system.refused",
  "Connection reset by peer": "system.lost",
  "Network is unreachable": "system.offline",
  "(?:Operation|Connection) timed out": "system.slow",
} as const;
export type SystemError = (typeof SYSTEM_ERRORS)[keyof typeof SYSTEM_ERRORS];

/** Baut aus den Sätzen eine Funktion, die Meldungen übersetzt. Unbekanntes bleibt stehen. */
export function translator(messages: Record<string, string>): (text: string) => string {
  const exact = new Map<string, string>();
  const entries: Entry[] = [];
  for (const [from, to] of Object.entries(messages)) {
    const { pieces, names } = parseTemplate(from);
    if (names.length === 0) exact.set(from, to);
    else entries.push({ pieces, names, to, weight: pieces.join("").length });
  }
  // Der Satz mit dem meisten festen Text gewinnt.
  entries.sort((a, b) => b.weight - a.weight);

  // Wo der Text steht: eine ganze Meldung, der Wert eines Platzhalters oder nur ein Teil eines
  // längeren Textes. Einzelne Wörter („Kommentare“) und kurze Muster („{} und {}“) zählen nur
  // dort, wo sie nicht auch in Worten des Agenten vorkommen.
  function translate(text: string, depth: number, place: "whole" | "value" | "part"): string {
    const known = place === "part" && /^[\p{L}\p{Pd}]+$/u.test(text) ? undefined : exact.get(text);
    if (known !== undefined || depth === 0) return known ?? text;
    const code = text.match(/^\[[a-z0-9_]+\] /)?.[0];
    if (code) return code + translate(text.slice(code.length), depth, place);
    for (const entry of entries) {
      if (entry.weight < SHORT && place !== "value") break;
      const values = match(entry, text);
      if (!values) continue;
      let next = 0;
      return entry.to.replace(PLACEHOLDER, (_, name: string) => translate(values[name || String(next++)], depth - 1, "value"));
    }
    // Mehrere Meldungen untereinander oder eine Meldung hinter „name: “.
    if (text.includes("\n")) return text.split("\n").map((line) => translate(line, depth - 1, "part")).join("\n");
    const colon = text.indexOf(": ");
    if (colon > 0) return text.slice(0, colon + 2) + translate(text.slice(colon + 2), depth - 1, "part");
    return text;
  }
  return (text) => translate(text, DEPTH, "whole");
}
