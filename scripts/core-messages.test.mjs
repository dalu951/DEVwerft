// Jede Meldung aus dem Rust-Kern braucht eine englische Fassung (ADR-0089). Schlägt der
// Test an: den genannten Satz in die passende Datei unter src/lib/i18n/core/ eintragen,
// links genau wie im Rust-Code, rechts auf Englisch.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { coreMessages as translations } from "../src/lib/i18n/index.svelte";
import { parseTemplate } from "../src/lib/i18n/said";
import { coreMessages, messagesOf, unescapeRust } from "./core-messages.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const { all, shown } = coreMessages(root);
const known = Object.assign({}, ...translations);

describe("Meldungen des Kerns", () => {
  it("haben alle eine englische Fassung", () => {
    expect(shown.size).toBeGreaterThan(700);
    const missing = [...shown].filter(([text]) => !known[text]?.trim());
    expect(missing.map(([text, files]) => `${files[0]}: ${text}`)).toEqual([]);
  });

  it("gibt es im Rust-Code noch genau so", () => {
    expect(Object.keys(known).filter((text) => !all.has(text))).toEqual([]);
  });

  it("nennen auf Englisch dieselben Werte und kein Deutsch", () => {
    const names = (text) => [...new Set(parseTemplate(text).names)].sort().join();
    const wrong = Object.entries(known).filter(([de, en]) => names(de) !== names(en) || /[äöüßÄÖÜ„]/.test(en));
    expect(wrong).toEqual([]);
  });

  it("heißen in jedem Bereich gleich", () => {
    const wrong = translations.flatMap((area) => Object.entries(area)).filter(([de, en]) => known[de] !== en);
    expect(wrong).toEqual([]);
  });

  it("kommen in der Oberfläche übersetzt an, weil Aufrufe über #lib/tauri laufen", () => {
    const direct = readdirSync(join(root, "src"), { recursive: true })
      .map((name) => String(name).replaceAll("\\", "/"))
      .filter((name) => /\.(?:ts|svelte)$/.test(name) && !name.endsWith(".test.ts") && name !== "lib/tauri.ts")
      .filter((name) => /from "@tauri-apps\/api\/core"/.test(readFileSync(join(root, "src", name), "utf8")));
    expect(direct).toEqual([]);
  });
});

describe("messagesOf", () => {
  it("findet Fehlerarten und Meldungen, aber keine Protokolle, Kommentare und Tests", () => {
    const source = String.raw`
      // Err("Nur ein Kommentar.")
      #[error("Pfad „{0}“ fehlt")]
      Missing(String),
      fn a() -> Result<(), String> {
          let quote = '"';
          let raw = r#"Err("roh")"#;
          fault("Protokoll nicht lesbar", err);
          let note = "Der Rest bleibt liegen.";
          x.ok_or_else(|| "Kein Platz".to_string())?;
          y.map_err(|e| Error::Io(format!("Lesen: {e}")))?;
          Err("Ein langer \
               Satz".into())
      }
      #[cfg(test)]
      mod tests { fn b() { Err("Nur im Test") } }`;
    const found = messagesOf(source);
    expect(found.shown).toEqual(["Pfad „{0}“ fehlt", "Kein Platz", "Lesen: {e}", "Ein langer Satz"]);
    expect(found.sentences).toEqual(["Der Rest bleibt liegen."]);
    expect(found.all).not.toContain("Nur im Test");
  });

  it("liest Rust-Zeichen wie Rust", () => {
    expect(unescapeRust(String.raw`a\n\"b\" \u{e4} \\`)).toBe('a\n"b" ä \\');
  });
});
