# ADR-0161: Code in kleinen Schritten gesund halten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0028
- **Kontext:** Code, den Agenten schreiben, wächst mit jeder Änderung: Altes bleibt stehen, Gleiches entsteht zweimal,
  Dateien werden lang. Jede spätere Änderung wird dadurch langsamer und teurer. DEVwerft suchte bisher nicht danach.
- **Optionen:** fertige Werkzeuge mitliefern (knip, jscpd, ESLint-Regeln: neue Abhängigkeiten, teils führen sie
  Einstellungen des Projekts aus) · einen Agenten den Code beurteilen lassen (kostet jedes Mal, urteilt jedes Mal
  anders) · selbst wenige Dinge zählen, die sich sicher zählen lassen, und einen Agenten nur für das Aufräumen holen
- **Entscheidung:** Der dritte Weg, `care::health`, zuerst für JavaScript und TypeScript samt Svelte und Vue.
  - **Gemessen wird ein gesicherter Stand, nie der Ordner.** Der Verlauf der letzten sechs Monate kommt damit sofort
    aus Git (`Repo::texts_at`, `Repo::commits_at`), und DEVwerft speichert keine Messwerte. Nichts wird ausgeführt.
  - **Drei Maße, im Zweifel zu wenig.** Lang ist eine Datei ab 400 Zeilen Code. Doppelt sind acht gleiche Zeilen
    hintereinander. Unbenutzt ist nur, wessen Name im ganzen Projekt genau einmal vorkommt, auch Kommentare und Tests
    zählen als Benutzung. Was Rahmenwerke, Menschen oder andere Projekte aufrufen, bleibt außen vor.
  - **Höchstens ein Versuch in 30 Tagen, ein Fund auf einmal.** Das Ungefährlichste zuerst: Unbenutztes, Doppeltes,
    lange Dateien. Kein zweiter Vorschlag, solange der letzte offen ist. Was nicht klappte, ruht ein halbes Jahr. Kam
    der Agent gar nicht zum Arbeiten, zählt der Versuch nicht.
  - **Ohne Beweis kein Start.** Vorher müssen Tests laufen und grün sein oder aufgehobene Klickwege (ADR-0125) klappen.
  - **DEVwerft urteilt, nicht der Agent.** Verworfen wird, wenn Tests, Einstellungen oder etwas anderes als Quellcode
    geändert ist, eine vorher grüne Prüfung fehlt oder rot ist, ein Klickweg nicht mehr klappt, etwas stummgeschaltet
    ist, mehr als zehn Dateien oder 600 Zeilen betroffen sind oder die Messung nicht besser wird. Kein Maß darf
    schlechter werden, auch die Zahl der Verzweigungen nicht. Einmal darf der Agent nachbessern.
  - **Ab Werk aus.** Ein Agent kostet, deshalb wählt der Mensch im Autopiloten selbst einen aus (`Settings::tidy`). Auf
    Klick geht es auch ohne Autopiloten. Zusammenführen entscheidet immer der Mensch. Ohne Konto beim Git-Dienst bleibt
    die Arbeitskopie liegen.
- **Grenzen:** Andere Sprachen fehlen. Doppeltes in Vorlagen (HTML-Teil von Svelte und Vue) und Unbenutztes innerhalb
  von Klassen und Funktionen zählt nicht mit. Wird ein Name anderswo zufällig benutzt, fehlt der Fund. Ein Vorschlag ist
  so sicher wie die Tests des Projekts. Weniger Zeilen heißt nicht immer besser, deshalb bleibt das Ansehen beim
  Menschen. Nicht mit echtem Modell geprüft.
- **Folgen:** Wer ein neues Maß ergänzt, nimmt es in `Sum` auf und entscheidet in `tidy::simpler`, dass es nicht
  schlechter werden darf. Gemessen wird nur, was `source::measured` zulässt, und nur das darf der Agent ändern.
