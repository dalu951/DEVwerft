# ADR-0102: Übrig gebliebene Konfliktzeichen halten das Übernehmen an

- **Status:** angenommen (2026-12-24), ergänzt ADR-0019, ADR-0075 und ADR-0101
- **Kontext:** Zwei Funde aus dem Durchspielen von 0.1.3:
  - Für Git ist ein Konflikt gelöst, sobald die Datei mit `git add` im Index steht. Tut ein Agent das,
    ohne die Stelle aufzulösen, stehen `<<<<<<<` und `>>>>>>>` im Commit und gelangen mit „Übernehmen“
    nach main. Dieselbe Lücke hatten Merge, Cherry-Pick und das Abschließen eines Konflikts unter „Git“,
    „Feature bauen“, die CI-Reparatur, Automationen, das Abarbeiten von PR-Kommentaren, große
    Versionssprünge und eigene Änderungen in „Mein Produkt“.
  - Nach dem Zurückgehen in einer Sitzung liegt die Rücknahme ungesichert im Projektordner.
    „Übernehmen“ verlangte dann nur, sie zu committen, ohne einen Weg dorthin.
- **Optionen:** `git diff --check` (meldet auch Leerzeichen und jede Überschrift aus `=======`, kennt
  keine gewollten Beispiele) · jede Datei mit Konfliktzeichen sperren (trifft Tests und Doku, die solche
  Zeichen zeigen) · nur neue Abschnitte melden, der Mensch entscheidet · die Rücknahme von selbst
  committen (greift ungefragt in den Verlauf ein)
- **Entscheidung:**
  - **Nur Neues zählt.** `git/leftover.rs` vergleicht mit dem gemeinsamen Vorfahren, bei einem Merge
    mit beiden Seiten, auch über Umbenennungen hinweg. Eine Zeile `=======` allein zählt nicht. Eine
    eigene Länge aus `conflict-marker-size` in `.gitattributes` gilt. Codeblöcke in Markdown zählen nur,
    wenn sie bei einem Merge entstanden.
  - **Wo ein Mensch dabei ist,** hält DEVwerft vor dem Zusammenführen an, zeigt Datei und Zeile und
    bietet an, den Agenten aufräumen zu lassen. „Ist Absicht, weiter“ gilt nur für genau die gezeigten
    Stellen. Kommt eine dazu, fragt DEVwerft wieder. Beim normalen Commit bleibt es ein Hinweis.
  - **Wo niemand dabei ist,** gilt es als gescheiterte Prüfung. Der Agent bekommt die Stellen genannt und
    bessert nach. Gewollte Beispiele kennzeichnet er mit `conflict-marker-size`.
  - **Ungesichertes im Projektordner** ist beim Übernehmen kein Fehler mehr, sondern eine Rückfrage mit
    „Sichern und übernehmen“: erst ein eigener Commit, dann das Übernehmen. Stammt es vom Zurückgehen,
    sagt DEVwerft das. Von selbst sichert die App nichts.
- **Grenzen:** Committet ein Agent in einer freien Sitzung selbst im Projektordner, schaut niemand davor
  nach. Pull, Rebase und das Zusammenführen auf der Seite des Git-Dienstes sind ebenfalls ungeprüft.
  Ein halb gelöster Konflikt ohne übrige Zeichen fällt nicht auf, dafür sind Tests und Review da.
- **Folgen:** Neue Wege, die Arbeit eines Agenten nach main bringen, fragen `leftovers_between` oder
  `leftovers_since`, bevor sie etwas ändern.
