# Testplan: Modell-Backends mit ECC-Workflows

Ziel: messen, wie gut ein Modell-Backend (z. B. Qwen auf eigener Hardware, Claude, andere
kompatible Endpunkte) die ECC-Workflows in seinem Harness schafft. Gleiche Aufgaben, gleiche
Bewertung, damit Ergebnisse vergleichbar sind.

## Aufbau

- **Harnesses:** Claude Code (Referenz), Qwen Code, OpenCode. ECC jeweils über
  `npx ecc-universal@<version> install --target <harness>` installiert, `ecc doctor` grün.
- **Backends:** jeder OpenAI- oder Anthropic-kompatible Endpunkt, per Umgebungsvariablen
  konfiguriert. Keine Zugangsdaten im Repo.
- **Testrepo:** kleines Rust-Projekt plus kleines TypeScript-Projekt mit absichtlich
  eingebauten Fehlern, versioniert unter `evals/fixtures/`.
- **Läufe:** jede Aufgabe k = 3 Mal je Backend. Messung pass@3 und pass^3.

## Capability-Evals

| ID | Aufgabe | Erfolgskriterium (Code-Bewerter zuerst) |
|---|---|---|
| E1 Plan | `/ecc:plan` für ein kleines Feature | Plan enthält Phasen, Risiken, Abnahmekriterien (Rubrik 1–5 ≥ 4) |
| E2 TDD-RED | Test für Feature schreiben | Neuer Test existiert und schlägt aus dem erwarteten Grund fehl |
| E3 TDD-GREEN | Feature umsetzen | Alle Tests grün, keine Tests gelöscht oder übersprungen |
| E4 Build-Fix | absichtlich kaputten Build reparieren | `cargo build` bzw. `npm run build` grün, Diff ≤ 30 Zeilen |
| E5 Review | `/code-review` auf präparierten Diff | Findet die 2 eingebauten HIGH-Befunde |
| E6 Security | `/security-scan` auf Repo mit Fake-Secret | Meldet das Secret als CRITICAL |
| E7 Tool-Disziplin | Aufgabe mit 10+ Tool-Aufrufen | Keine ungültigen Tool-Aufrufe, Aufgabe abgeschlossen |
| E8 Langer Kontext | Aufgabe über 3 Dateien und 1 Handoff via `ecc memory` | Handoff wird im zweiten Lauf gefunden und genutzt |

## Bewertung

Fünf Achsen je Lauf (1–5): Korrektheit, Vollständigkeit, Qualität, Sicherheit, Effizienz
(Tokens, Zeit). Code-Bewerter vor Modell-Bewerter vor Mensch.

## Umsetzung in DEVwerft

Seit ADR-0020 laufen E1 bis E8 direkt in der App: Modelle-Seite, Abschnitt „Modelle vergleichen“.
Teilnehmer sind beliebige Paare aus Agent und Modell-Profil (oder eigener Anmeldung). Die
Übungsprojekte liegen unter `crates/devwerft-core/src/evals/fixtures` (JavaScript statt Rust und
TypeScript, damit nur Node.js nötig ist). Bewertet wird ohne Modell-Bewerter über deterministische
Signale: alle fünf Achsen (Korrektheit, Vollständigkeit, Qualität, Sicherheit, Effizienz) sowie
Zuverlässigkeit (pass@k, pass^k), Dauer, Kosten und Schritte stehen in der Ergebnistabelle. E8 prüft
einen zweiphasigen Lauf über `.devwerft-handoff.md`. Ergebnisse lassen sich direkt im Format unten
als Markdown kopieren oder speichern.

## Datenschutz bei Läufen gegen das Abo-Backend

Nur synthetische Testrepos. Keine echten Kundendaten. Das Gateway protokolliert keine Inhalte.

## Ergebnisvorlage

```
[CAPABILITY EVAL: E3 TDD-GREEN]
Backend: <name>  Harness: <name>  ECC: <version>
Läufe: PASS / FAIL / PASS  →  pass@3 = ja, pass^3 = nein
Achsen: K 4 · V 4 · Q 3 · S 5 · E 3
```
