# ADR-0089: Meldungen des Kerns übersetzen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0018
- **Kontext:** Die Oberfläche gab es auf Englisch, die Meldungen aus dem Rust-Kern nur auf Deutsch.
  Wer die App auf Englisch nutzt, las ausgerechnet im Fehlerfall einen deutschen Satz. ADR-0018 sah
  stabile Codes vor. Umgesetzt waren sie nur für den Dateibereich und das Diktieren. Betroffen sind
  rund 750 Sätze in 45 Fehlerarten und vielen einzelnen `Err("…")`.
- **Entscheidung:**
  - **Der deutsche Satz ist der Code.** Er steht mit seinen Platzhaltern schon an genau einer Stelle im
    Rust-Code, etwa `Branch nicht gefunden: {0}`. `src/lib/i18n/core/<bereich>.ts` ordnet ihm den
    englischen Satz zu. So arbeitet auch gettext. Am Rust-Code ändert sich dafür nichts.
  - **`said(text)`** erkennt den Satz wieder, liest die Werte heraus und setzt sie in den englischen Satz
    ein. Steckt in einem Wert wieder eine Meldung, wird auch sie übersetzt. Passen mehrere Sätze, gewinnt
    der mit dem meisten festen Text. Unbekanntes bleibt unverändert stehen, etwa Ausgaben von Git.
  - **`#lib/tauri`** ersetzt den direkten Import von `invoke`. Scheitert ein Befehl, ist seine Meldung dort
    schon übersetzt, die Ansichten bleiben, wie sie sind. Meldungen in Ereignissen und gespeicherten
    Daten zeigt die Oberfläche mit `said(…)` an.
  - **Ein Test hält beide Seiten zusammen:** `scripts/core-messages.test.mjs` liest die Meldungen aus dem
    Rust-Code. Er schlägt fehl, wenn eine keine englische Fassung hat, wenn sich ein deutscher Satz
    geändert hat, wenn Werte fehlen oder wenn jemand `invoke` direkt importiert. Ein Durchlauf in `e2e/`
    löst in der echten App Fehler aus und prüft, dass kein deutscher Satz übrig bleibt.
- **Warum so:**
  - Gespeicherte Meldungen im Verlauf erscheinen ebenfalls in der gewählten Sprache, auch alte.
  - Das Handy zeigt Meldungen vom Rechner in seiner eigenen Sprache, auch von älteren Versionen.
  - Mehrere Threads können gleichzeitig neue Meldungen anlegen, ohne sich in die Quere zu kommen.
- **Verworfen:**
  - *Codes für jede Fehlerart wie bei `FilesError`:* Der Code allein verliert die Werte. Dafür müssten alle
    Fehlerarten und fast 600 Befehle ein neues Format sprechen, und gespeicherte Meldungen blieben deutsch.
    Vorhandene Codes (`[changed_on_disk] …`) bleiben, wo die Oberfläche auf sie reagiert.
  - *Übersetzen im Kern:* Der Kern müsste die Sprache kennen, und Meldungen für Handy, Verlauf und
    Aufträge an Agenten kämen in der gerade eingestellten Sprache.
- **Folgen:**
  - Eine Meldung ist im Rust-Code ein ganzer Satz mit Platzhaltern, nicht aus Wortteilen zusammengesetzt.
  - Wer einen deutschen Satz ändert, ändert auch den Schlüssel. Der Test nennt ihn.
- **Grenzen:**
  - Der Test erkennt Meldungen an ihrer Form (`#[error]`, `Err(…)`, `ok_or(…)`, ganze Sätze). Kurze
    Bruchstücke in anderen Ausdrücken kann er übersehen.
  - Texte von Git, npm, Betriebssystem und Diensten bleiben, wie sie sind.
  - Eine schon angezeigte Fehlermeldung wechselt beim Umschalten der Sprache nicht mit.
  - Datumsangaben in Meldungen behalten die deutsche Schreibweise.
  - Roadmap-Verlauf und Titel von Commits und Pull Requests, die der Kern schreibt, bleiben deutsch.
