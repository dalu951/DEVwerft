# ADR-0114: Lücken in Paketen erst selbst schließen, und ein Ausweg um einen Fehler in npm 10

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0052 und ADR-0091
- **Kontext:** Im zweiten Probebau mit Gemini (ADR-0111) gingen 29 von 121 Minuten für Sicherheitslücken in Paketen
  drauf. Zwei Dinge kamen zusammen:
  - npm brach beim Sprung auf vitest 4 mit „Cannot read properties of null (reading 'edgesOut')“ ab. Das ist ein Fehler
    in npm 10, das mit Node.js 22 kommt. Nachgestellt mit npm 10.9.9: Der Sprung von vitest 2 oder 3 auf 4 scheitert immer,
    auch ohne Sperrdatei, ohne `node_modules` und mit `--force`. npm 11 und 12 schaffen ihn. Auch `npm update` bricht
    danach ab, die tägliche Pflege stünde also ebenfalls still.
  - Die Meldung sagt nichts über die Ursache. Der Agent darf keine Befehle ausführen, riet also von Versuch zu Versuch
    und schaltete am Ende `legacy-peer-deps` ein. Damit prüft npm nie wieder, ob Pakete zusammenpassen.
- **Optionen:** npm anheben (ändert den Rechner des Nutzers, und Node.js 22 bringt npm 10 immer wieder mit) · npm 11 nur
  für diesen Fall laden (holt und startet ein Programm, das die Schranke nie gesehen hat) · dem Agenten den Kniff erklären
  (kostet weiter Zeit und Geld) · selbst um den Fehler herumgehen
- **Entscheidung:**
  - **Ausweg in `care::npm`:** Nur bei genau diesem Absturz löst npm die Sperrdatei einmal mit `--legacy-peer-deps` auf.
    Sie gilt erst, wenn npm sie danach mit `--strict-peer-deps` annimmt. Sonst kommt die alte zurück, und statt des
    Absturzes steht da, welche Versionen nicht zusammenpassen. Im Projekt wird nichts eingestellt.
  - **Lücken schließt „Mein Produkt“ zuerst selbst** (`care::close_holes`), wenn sonst nichts zu beheben ist. Es hebt
    genannte Pakete auf die Version, die alle Lücken schließt, samt Geschwistern: gleicher Namensstamm, jetzt gleiche
    Version, und die neue gibt es auch dort (`vitest` und `@vitest/coverage-v8`). Mitgezogenes steigt im erlaubten Bereich.
  - **Es bleibt nur, was besteht:** Schranke, Tests und Builds müssen grün und weniger Lücken offen sein. Sonst ist der
    Stand wie vorher, und der Agent bekommt den Auftrag wie bisher. Ohne Prüfungen im Projekt versucht DEVwerft es nicht.
- **Geprüft** mit npm 10.9.9, dem echten Verzeichnis und der echten Datenbank an vier Projekten mit Paketen vom Oktober
  2025 (vitest 2 und 3, mit vite 5, 6 und 7, coverage-v8, React, jsdom): Von 156 Meldungen blieb eine, in 9 bis
  18 Sekunden je Projekt, ohne die Tests des Projekts. Die übrige braucht eine neue Hauptversion von jsdom. Ein ganzer Bau mit
  echtem Modell lief damit noch nicht.
- **Grenzen:** Stehen mehrere Versionen eines Pakets in der Sperrdatei, hebt DEVwerft es nicht über den erlaubten Bereich
  an. Verlangt eine Korrektur eine neue Hauptversion des Pakets, das sie mitzieht, ist der Agent an der Reihe. Arbeitskopien
  ohne Sperrdatei nutzen den Ausweg nicht.
- **Folgen:** `npm install` und `npm update` im Projekt laufen über `care::npm`. Bringt Node.js 22 einmal ein npm ohne den
  Fehler mit, wird der Ausweg von selbst nie gebraucht.
