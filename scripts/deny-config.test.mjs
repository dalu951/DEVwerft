// Guard-Test für `deny.toml`: Hält die Supply-Chain-Regeln für `cargo deny` streng,
// nachvollziehbar begründet und frei von Duplikaten.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const denyPath = join(root, "deny.toml");

/** Liefert die Zeilen einer TOML-Sektion bis zur nächsten Überschrift. */
function sectionLines(text, name) {
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((line) => line.trim() === `[${name}]`);
  if (start === -1) return null;
  const body = [];
  for (let i = start + 1; i < lines.length; i++) {
    if (/^\s*\[/.test(lines[i])) break;
    body.push(lines[i]);
  }
  return body;
}

/** Liest einen einfachen Schlüssel-Wert-Eintrag (Zahl oder String) aus einer Sektion. */
function scalarValue(lines, key) {
  const pattern = new RegExp(`^\\s*${key}\\s*=\\s*([^#]+?)\\s*(?:#.*)?$`);
  for (const line of lines ?? []) {
    const match = pattern.exec(line);
    if (!match) continue;
    const raw = match[1].trim();
    if (/^".*"$/.test(raw)) return raw.slice(1, -1);
    if (/^\d+$/.test(raw)) return Number(raw);
    return raw;
  }
  return undefined;
}

/** Extrahiert Einträge eines mehrzeiligen TOML-Arrays samt Begründungskommentar. */
function arrayEntries(lines, key) {
  const start = (lines ?? []).findIndex((line) => new RegExp(`^\\s*${key}\\s*=\\s*\\[`).test(line));
  if (start === -1) return null;
  const entries = [];
  let pendingComment = "";
  for (let i = start; i < lines.length; i++) {
    const rawLine = lines[i];
    const line = i === start ? rawLine.replace(/^\s*[^=]+=\s*\[/, "") : rawLine;
    const trimmed = line.trim();
    if (trimmed.startsWith("#")) {
      const comment = trimmed.replace(/^#+\s*/, "");
      if (comment) pendingComment = pendingComment ? `${pendingComment} ${comment}` : comment;
      continue;
    }
    const inlineCommentMatch = /\s+#\s*(.+)$/.exec(trimmed);
    const inlineComment = inlineCommentMatch ? inlineCommentMatch[1].trim() : "";
    const stringMatch = /^"([^"]+)"/.exec(trimmed);
    if (stringMatch) {
      entries.push({ value: stringMatch[1], reason: inlineComment || pendingComment });
      pendingComment = "";
    } else {
      const tableMatch = /^\{[^}]*id\s*=\s*"([^"]+)"[^}]*\}/.exec(trimmed);
      if (tableMatch) {
        const reasonMatch = /reason\s*=\s*"([^"]*)"/.exec(trimmed);
        const reason = reasonMatch ? reasonMatch[1].trim() : inlineComment || pendingComment;
        entries.push({ value: tableMatch[1], reason });
        pendingComment = "";
      }
    }
    if (trimmed.includes("]")) break;
  }
  return entries;
}

/** Findet doppelt vorkommende Werte in einer Liste. */
function duplicates(values) {
  const seen = new Set();
  const dupes = new Set();
  for (const value of values) {
    if (seen.has(value)) dupes.add(value);
    seen.add(value);
  }
  return [...dupes];
}

/** Prüft eine `deny.toml`-Konfiguration auf alle erwarteten Regeln. */
export function validateDenyConfig(text) {
  const errors = [];
  const advisories = sectionLines(text, "advisories");
  const licenses = sectionLines(text, "licenses");
  const bans = sectionLines(text, "bans");
  const sources = sectionLines(text, "sources");

  if (!advisories) errors.push("Sektion [advisories] fehlt.");
  if (!licenses) errors.push("Sektion [licenses] fehlt.");
  if (!bans) errors.push("Sektion [bans] fehlt.");
  if (!sources) errors.push("Sektion [sources] fehlt.");

  if (advisories && scalarValue(advisories, "version") !== 2) {
    errors.push("[advisories] muss version = 2 nutzen.");
  }
  if (licenses && scalarValue(licenses, "version") !== 2) {
    errors.push("[licenses] muss version = 2 nutzen.");
  }
  if (bans && scalarValue(bans, "wildcards") !== "deny") {
    errors.push('[bans] muss wildcards = "deny" setzen.');
  }
  if (sources && scalarValue(sources, "unknown-registry") !== "deny") {
    errors.push('[sources] muss unknown-registry = "deny" setzen.');
  }
  if (sources && scalarValue(sources, "unknown-git") !== "deny") {
    errors.push('[sources] muss unknown-git = "deny" setzen.');
  }

  const ignore = advisories ? (arrayEntries(advisories, "ignore") ?? []) : [];
  for (const entry of ignore) {
    if (entry.value.startsWith("RUSTSEC-") && !entry.reason.trim()) {
      errors.push(`RUSTSEC-Ausnahme ohne Begründung: ${entry.value}`);
    }
  }
  for (const dupe of duplicates(ignore.map((entry) => entry.value))) {
    errors.push(`Doppelter Eintrag in [advisories].ignore: ${dupe}`);
  }

  const allow = licenses ? (arrayEntries(licenses, "allow") ?? []) : [];
  const allowedValues = allow.map((entry) => entry.value);
  for (const required of ["MPL-2.0", "MIT", "Apache-2.0"]) {
    if (!allowedValues.includes(required)) {
      errors.push(`Pflichtlizenz fehlt in [licenses].allow: ${required}`);
    }
  }
  for (const dupe of duplicates(allowedValues)) {
    errors.push(`Doppelter Eintrag in [licenses].allow: ${dupe}`);
  }

  return errors;
}

describe("deny.toml", () => {
  it("existiert und erfüllt alle Supply-Chain-Regeln", () => {
    expect(existsSync(denyPath)).toBe(true);
    const text = readFileSync(denyPath, "utf8");
    expect(validateDenyConfig(text)).toEqual([]);
  });

  it("erkennt fehlende Begründungen, Duplikate und gelockerte Regeln", () => {
    const broken = `
[advisories]
version = 2
ignore = [
  "RUSTSEC-2026-0001",
  "RUSTSEC-2026-0001", # doppelt
]

[licenses]
version = 2
allow = [
  "MIT",
  "MIT",
]

[bans]
wildcards = "warn"

[sources]
unknown-registry = "allow"
unknown-git = "deny"
`;
    const errors = validateDenyConfig(broken);
    expect(errors).toContain("RUSTSEC-Ausnahme ohne Begründung: RUSTSEC-2026-0001");
    expect(errors).toContain("Doppelter Eintrag in [advisories].ignore: RUSTSEC-2026-0001");
    expect(errors).toContain("Doppelter Eintrag in [licenses].allow: MIT");
    expect(errors).toContain('[bans] muss wildcards = "deny" setzen.');
    expect(errors).toContain('[sources] muss unknown-registry = "deny" setzen.');
    expect(errors).toContain("Pflichtlizenz fehlt in [licenses].allow: MPL-2.0");
    expect(errors).toContain("Pflichtlizenz fehlt in [licenses].allow: Apache-2.0");
  });

  it("akzeptiert auch Kommentarzeilen und Tabellen-Einträge als Begründung", () => {
    const valid = `
[advisories]
version = 2
ignore = [
  # Nur Wartungshinweis, keine Sicherheitslücke.
  "RUSTSEC-2026-0370",
  { id = "RUSTSEC-2026-0371", reason = "Transitiv über zbus 5." },
]

[licenses]
version = 2
allow = [
  "MIT",
  "Apache-2.0",
  "MPL-2.0",
]

[bans]
wildcards = "deny"

[sources]
unknown-registry = "deny"
unknown-git = "deny"
`;
    expect(validateDenyConfig(valid)).toEqual([]);
  });
});
