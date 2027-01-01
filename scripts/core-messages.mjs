// Liest die Meldungen aus dem Rust-Code, die ein Nutzer zu sehen bekommt (ADR-0089).
// scripts/core-messages.test.mjs vergleicht sie mit src/lib/i18n/core/.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const ROOTS = ["crates/devwerft-core/src", "crates/devwerft-link/src", "mobile/src-tauri/src", "src-tauri/src"];

/** Hier beginnt eine Meldung: Fehlerart, `Err(…)`, `ok_or(…)`, `map_err(…)`, `XyError::Art(…)` … */
const OPENERS = [
  String.raw`#\[error\(`,
  String.raw`\bErr(?:::<[^;{}]*?>)?\(`,
  String.raw`\bok_or\(`,
  String.raw`\bok_or_else\(\|\|`,
  String.raw`\bmap_err\(\|[^|]*\|`,
  String.raw`\b\w*(?:Error|Failure|Stop)::\w+\(`,
  String.raw`\b(?:invalid|hold|write_str)\(`,
  String.raw`\b(?:error|problem|hold)(?::| =) Some\(`,
];
/** Dazwischen dürfen Hüllen stehen: `Self::Art(`, `format!(`, `{`, `return`. */
const WRAPPERS = String.raw`(?:\s|\{|return\b|\b[\w:]+!?\()*`;
const OPENER = new RegExp(`(?:${OPENERS.join("|")})${WRAPPERS}$`);
/** Protokoll und Abbrüche, die niemand in der Oberfläche liest. */
const INTERNAL = /\b(?:fault|private_fault|expect|unreachable!|panic!|writeln!|println!)\($/;

/** Ein ganzer deutscher Satz ist fast immer eine Meldung, auch wenn er anders entsteht. */
const SENTENCE = /^["„\p{Lu}{][^\n]*[.?!…]$/u;
const GERMAN = /[äöüßÄÖÜ]|\b(?:nicht|der|die|das|ist|wurden?|keine?n?|und|für|mit|eine?|hat|noch|schon|zu|gibt|von|im|auf)\b/i;

/** Hier stehen Sätze für Agenten und Texte, die ihre englische Fassung schon mitbringen. */
const OTHER_TEXTS = [
  "autopilot/verdict.rs", // Kommentar am Pull Request, deutsch wie alle
  "autopilot/version_text.rs", // Pull Request, deutsch wie alle
  "care/changelog.rs", // Änderungsliste des Projekts, deutsch wie alle
  "health/pr.rs", // Pull Request, deutsch wie alle
  "copies/mod.rs", // Hinweis an den Agenten
  "evals/tasks.rs", // Aufträge, Titel stehen in messages/evals.ts
  "foreign.rs", // Hinweis an den Agenten
  "history/handoff.rs", // Übergabe, in beiden Sprachen
  "inbox/notice.rs", // Hinweise des Systems, in beiden Sprachen
  "inbox/push.rs", // in beiden Sprachen
  "journey/copy.rs", // Herkunft in der Idee, für den Agenten, in beiden Sprachen
  "upgrade/pr.rs", // Pull Request, deutsch wie alle
  "commands/autopilot.rs", // Hinweis des Systems
];

/** Kommentare, rohe Texte und einzelne Zeichen wie `'"'` überspringen, Gruppe 2 ist ein Text. */
const TOKEN = /\/\/.*|\/\*[\s\S]*?\*\/|\br(#*)"[\s\S]*?"\1|'(?:\\u\{\w+\}|\\.|[^\\'])'|"((?:[^"\\]|\\[\s\S])*)"/g;

/** Ohne die Tests am Ende der Datei. */
function production(source) {
  return source.split(/#\[cfg\(test\)\]\s*(?:pub(?:\([a-z]+\))? )?mod \w+ \{/)[0];
}

/** Der Text, wie ihn Rust versteht. */
export function unescapeRust(text) {
  return text.replace(/\\(?:\r?\n\s*|u\{([0-9a-fA-F]+)\}|([\s\S]))/g, (_, code, char) => {
    if (code) return String.fromCodePoint(parseInt(code, 16));
    if (char === undefined) return "";
    return { n: "\n", t: "\t", r: "\r", 0: "\0" }[char] ?? char;
  });
}

/** Alle Texte einer Quelldatei: `all` jeder, `shown` die Meldungen, `sentences` weitere deutsche Sätze. */
export function messagesOf(source) {
  const code = production(source).replace(/\r\n/g, "\n");
  const all = [];
  const shown = [];
  const sentences = [];
  for (const match of code.matchAll(TOKEN)) {
    if (match[2] === undefined) continue;
    const text = unescapeRust(match[2]);
    all.push(text);
    const before = code.slice(Math.max(0, match.index - 160), match.index).trimEnd();
    if (INTERNAL.test(before) || !/\p{L}{2}/u.test(text.replace(/\{[^{}]*\}/g, ""))) continue;
    if (OPENER.test(before)) shown.push(text);
    else if (SENTENCE.test(text) && GERMAN.test(text)) sentences.push(text);
  }
  return { all, shown, sentences };
}

/** Jede Meldung im Rust-Code mit den Dateien, in denen sie steht. */
export function coreMessages(root) {
  const all = new Set();
  const shown = new Map();
  for (const dir of ROOTS) {
    for (const name of readdirSync(join(root, dir), { recursive: true }).map(String).sort()) {
      if (!name.endsWith(".rs") || /(?:^|[\\/_])tests?(?:\.rs$|[\\/])/.test(name)) continue;
      const found = messagesOf(readFileSync(join(root, dir, name), "utf8"));
      for (const text of found.all) all.add(text);
      const file = `${dir}/${name.replaceAll("\\", "/")}`;
      const others = OTHER_TEXTS.some((other) => file.endsWith(`/${other}`));
      for (const text of others ? found.shown : [...found.shown, ...found.sentences]) {
        shown.set(text, [...(shown.get(text) ?? []), file]);
      }
    }
  }
  return { all, shown };
}
