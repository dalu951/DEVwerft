# ADR-0020: Modelle mit Übungsaufgaben vergleichen

- **Status:** angenommen (2026-12-19)
- **Kontext:** Wer eigene Modelle betreibt (z. B. Qwen auf eigener Hardware) oder den Abo-Zugang
  nutzt, will wissen, wie gut ein Backend in seinem Agenten die Arbeitsweise schafft, im Vergleich
  zu anderen. Der Testplan steht in `docs/evals/modell-backends.md`.
- **Entscheidung:**
  - Ein **Teilnehmer** ist ein Paar aus Agent (Harness) und Modell-Profil oder eigener Anmeldung.
    Die Umgebung kommt aus `ModelStore::profile_env`, unabhängig von der Zuordnung auf der
    Modelle-Seite. Höchstens 6 Teilnehmer, 1 bis 5 Durchgänge je Aufgabe.
  - Sieben eingebaute Aufgaben nach dem Testplan: Planen (E1), Test zuerst (E2), Umsetzen bis grün
    (E3), Fehler beheben (E4), Code prüfen (E5), Sicherheit (E6), Umbenennen (E7). E8 (Übergabe über
    mehrere Sitzungen) folgt später.
  - Jeder Durchgang läuft in einem **frischen Übungsprojekt** im Temp-Ordner mit eigenem Git-Repo.
    Die Projekte sind synthetisch, liegen im Code (`crates/devwerft-core/src/evals/fixtures`) und
    brauchen nur Node.js (`node --test`, keine Pakete). Eigene Projekte werden nie angefasst.
  - Einrichtung je Projekt (Kimi, Gemini) passiert vor dem Ausgangs-Commit und zählt nicht als
    Änderung. Versteckte Ordner zählen nie.
  - **Bewertung: Code zuerst.** Tests ausführen, Diff messen (git2), Dateien lesen. Nur Plan, Review
    und Sicherheit prüfen die Schlussantwort auf feste Merkmale. Kein Modell als Bewerter, damit das
    Ergebnis nicht vom bewertenden Modell abhängt.
  - Reihenfolge: je Aufgabe und Durchgang alle Teilnehmer nacheinander, damit auch ein abgebrochener
    Vergleich faire Zwischenstände liefert. Zeitlimit 15 Minuten je Durchgang.
  - Ablage: `<app_data_dir>/evals/<id>.json` mit Ergebnis, Dauer, Kosten, Schrittzahl und Gründen
    fürs Nichtbestehen. **Keine Eingaben oder Antworten der Modelle.**
  - Oberfläche: Abschnitt „Modelle vergleichen“ auf der Modelle-Seite. Die Arbeitsweise im
    Hintergrund (ECC) wird nicht genannt, sie läuft wie in jeder Sitzung mit (ADR-0008).
- **Folgen:** Ergebnisse sind zwischen Backends und Agenten vergleichbar (pass@k, pass^k, Dauer,
  Kosten). Nur Node.js ist Voraussetzung. Die Merkmal-Prüfung der Antworten ist bewusst grob; sie
  erkennt fehlende Befunde, bewertet aber keine Qualität im Detail.

## Nachtrag (2026-12-22): E8-Übergabe, 5-Achsen-Rubrik und Markdown-Export

- **E8 (`TaskId::Handoff`):** Zweiphasige Aufgabe über drei Dateien (`config.js`, `parser.js`,
  `formatter.js`) plus Tests. Sitzung 1 analysiert alle drei Dateien und legt `.devwerft-handoff.md`
  an; eine frische Sitzung 2 setzt die Änderung allein anhand dieser Übergabedatei bis `npm test`
  grün um. Die Bewertung liest `.devwerft-handoff.md` direkt über `Workspace::read`, da versteckte
  Dateien in `Changes` weiterhin nicht gezählt werden.
- **5-Achsen-Rubrik (`RubricScores` / `RubricAverages`):** Jede Auswertung berechnet
  deterministisch und ohne Modell-Bewerter fünf Werte (1–5): Korrektheit, Vollständigkeit,
  Qualität, Sicherheit und Effizienz. Felder sind mit `#[serde(default)]` abwärtskompatibel zu
  älteren gespeicherten Berichten.
- **Markdown-Export (`export_markdown`):** Formatiert einen gespeicherten Vergleich im Muster von
  `docs/evals/modell-backends.md` zum Kopieren oder Speichern über einen Dialog.

