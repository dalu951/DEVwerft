# ADR-0049: Budget als Bremse vor jedem Agentenstart

- **Status:** angenommen
- **Datum:** 2026-12-23

## Kontext

Seit ADR-0035 gibt es Monatsbudgets. Geprüft wurden sie nur in „Mein Produkt“. CI-Reparatur,
PR-Prüfung, Ideensuche, geführter Ablauf und freie Sitzungen liefen weiter. PR-Prüfung,
CI-Reparatur, Forschung und Modellvergleich standen nicht einmal im Verbrauch. Grenzen gab es nur
in Dollar, Codex und Gemini melden aber nur Tokens. Projektgrenzen ließen sich speichern, aber
nirgends eingeben.

## Entscheidung

- **Ein Zähler je Lauf (`history::Meter`).** Er prüft vor dem Start, zählt mit und schreibt den
  Verbrauch genau einmal auf. `HarnessAgent::new` verlangt ihn, ein neuer Startweg ohne Budget
  lässt sich damit nicht übersetzen. Die zwei Stellen, die `SessionProcess` selbst starten (freie
  Sitzungen, Modellvergleich), fragen ihn ausdrücklich. `tests/budget.rs` führt die Liste der
  Startwege und schlägt fehl, wenn einer dazukommt.
- **Gemeinsame Bücher (`history::Books`).** Der Verbrauch laufender Agenten zählt schon mit,
  bevor er in `usage.jsonl` steht. Mehrere Läufe können die Grenze so nicht gemeinsam übersehen.
- **Vor jedem Schritt, nicht nur vor dem Auftrag.** Ein Ablauf aus vielen Schritten hält an,
  sobald die Grenze erreicht ist. Ein laufender Schritt wird nicht abgebrochen, denn seine Kosten
  stehen erst am Ende fest und seine Arbeit wäre verloren. Eine Roadmap-Aufgabe gilt danach nicht
  als gescheitert, „Mein Produkt“ fragt den Menschen.
- **Von selbst: nie über das Budget. Von Hand: nachfragen.** Die Oberfläche fragt vor dem Start
  („Trotzdem starten?“) und schickt die Zustimmung als `overBudget` mit. Sie gilt für diesen einen
  Auftrag. Das Backend prüft selbst noch einmal. Vom Handy aus gilt das Budget streng, weil dort
  niemand nachfragen kann.
- **Token-Grenzen** neben Dollar, insgesamt und je Projekt. Gezählt werden Ein- und Ausgabe
  zusammen, wie in der Anzeige.
- **Im Zweifel anhalten.** Lassen sich Budget oder Verbrauch nicht lesen, startet nichts von
  selbst. Ohne Budget ändert sich nichts.

## Konsequenzen

- Das Budget kann um höchstens die gerade laufenden Schritte überschritten werden.
- Kimi Code meldet weder Kosten noch Tokens und lässt sich so nicht bremsen. Die Oberfläche und
  das Handbuch sagen das. Dasselbe gilt für Dollar-Grenzen bei Codex und Gemini.
- Wird ein Agent mitten im Schritt angehalten, meldet er oft keinen Verbrauch. Der fehlt dann.
- Der Autopilot der Repo-Pflege startet selbst keine Agenten und braucht deshalb keine Prüfung.
- Modellvergleiche gehören zu keinem Projekt. Für sie zählt nur das Budget für alles.
