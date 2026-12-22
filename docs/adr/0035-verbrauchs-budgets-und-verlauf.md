# ADR-0035: Verbrauchs-Budgets, Tagesverlauf und CSV-Export

- **Status:** angenommen
- **Datum:** 2026-12-22

## Kontext

Die Verbrauchsübersicht auf der Modelle-Seite zeigte bisher nur Gesamtwerte
sowie eine Aufschlüsselung nach Modell und Projekt. Es fehlten:

1. Ein lokales Monatsbudget (optional zusätzlich je Projekt) mit klarer
   Warnschwelle,
2. Ein zeitlicher Tagesverlauf für den gewählten Zeitraum,
3. Eine Aufschlüsselung nach Aufgabenart (`session`, `flow`, `ideas`, …),
4. Ein Export der lokalen Verbrauchszeilen als CSV.

## Entscheidung

- **Abwärtskompatible Erfassung (`UsageEntry::kind`):** Neues optionales Feld
  `#[serde(default)] pub kind: Option<String>`. Ältere Zeilen in `usage.jsonl`
  bleiben vollständig lesbar und erscheinen in `by_kind` unter `None`.
- **Tagesverlauf (`DailyUsage`):** Gruppierung nach UTC-Tag (`YYYY-MM-DD`) mit
  der reinen Ganzzahl-Umrechnung nach Howard Hinnant — ohne zusätzliche
  Laufzeitabhängigkeit.
- **Lokale Budgets (`BudgetStore`):** Konfiguration in
  `<app_config_dir>/budget.json` mit `monthly_usd`, `warn_percent` (`1..=100`)
  und optionaler Map `per_project_usd`. Negative, `NaN`- oder unendliche Werte
  werden beim Speichern abgelehnt.
- **Sicherer CSV-Export (`export_csv`):** RFC-4180-Escaping kombiniert mit
  Schutz vor Formel-Injection (Werte mit führendem `=`, `+`, `-`, `@`, `\t`
  oder `\r` erhalten ein vorangestelltes `'`).
- **Diagramm:** Reines Inline-SVG ohne Chart-Bibliothek.

## Konsequenzen

- Alle Daten bleiben ausschließlich lokal auf dem Rechner des Nutzers.
- Keine neuen Abhängigkeiten in Rust oder JavaScript.
