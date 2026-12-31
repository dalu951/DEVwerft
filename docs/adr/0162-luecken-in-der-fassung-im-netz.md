# ADR-0162: Sicherheitslücken in der Fassung im Netz schließen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044, ADR-0114, ADR-0128 und ADR-0136
- **Kontext:** Die tägliche Pflege schließt Lücken im Projekt. Im Netz läuft aber die Fassung, die zuletzt veröffentlicht
  wurde, manchmal seit Monaten. `changed_since` sagt nur, dass etwas neuer ist, nicht, dass es eilt, und der Posteingang
  kannte dafür keinen Grund. Eine Lücke im Netz blieb offen, obwohl die Korrektur auf dem Rechner lag.
- **Optionen:** den Pflegebericht auf den veröffentlichten Commit anwenden (meldet auch jede Lücke in Bündlern und
  Prüfprogrammen, die niemand ausliefert) · `dev` aus der Sperrdatei nehmen (bei gebauten Seiten steht dort oft alles,
  auch das Ausgelieferte) · die Dateien der gebauten Seite nach Paketnamen durchsuchen (nach dem Verkleinern steht
  keiner mehr darin) · jede geprüfte Pflege gleich veröffentlichen (Online geht nichts ohne Ja)
- **Entscheidung:**
  - **Nur was hinausgeht, zählt** (`publish::shipped`). Aus der Sperrdatei entsteht ein Graph (npm, pnpm, Yarn, Bun).
    Ausgangspunkte sind Pakete, die der Quelltext einbindet, bekannte Grundgerüste und normale Abhängigkeiten, die kein
    bekanntes Werkzeug sind. An Werkzeugen endet die Suche. Im Zweifel, etwa ohne lesbares Manifest, zählt alles mit.
    Seiten ohne Bauschritt bringen nichts mit, Produkte mit eigenem Server auch Pakete anderer Sprachen.
  - **Zwei Stände, eine Anfrage** (`publish::shield`). Zweimal am Tag und nach jeder Änderung vergleicht DEVwerft den
    veröffentlichten Commit und den geprüften Hauptstand mit OSV. Geprüft heißt: Das Produkt ist fertig, nichts läuft, und
    seit dem Pflegebericht kam nichts dazu. Eine Lücke gilt als geschlossen, wenn keine ihrer Kennungen übrig ist.
  - **Kein zweiter Weg zur Korrektur.** Fällt eine Lücke neu auf, kommt nur die tägliche Pflege früher dran
    (`Journey::hasten_care`), höchstens einmal je Stunde. Sie hebt Pakete an, prüft und berichtet wie immer.
  - **„Wartet auf dich“ erst, wenn der Mensch etwas tun kann:** Die Korrektur liegt bereit, oder ein Paket im Netz ist als
    Schadsoftware gemeldet. Was noch keine Korrektur hat, steht nur auf der Karte.
  - **Ohne Nachfrage nur mit Schalter,** je Produkt und ab Werk aus. Zusätzlich muss alles stimmen: seit der Fassung im Netz
    nur andere Paketversionen (`only_packages_changed`), Endkontrolle ohne offene Punkte, gleiches Aussehen, keine neue
    Lücke, beim Vorbereiten weder offene Daten noch fremde Dateien auf dem Webspace. Es gelten Arbeitszeiten und die
    angehaltene Automatik. Danach folgt die Prüfung online samt Zurück (ADR-0136). Jeder Stand bekommt einen Versuch,
    dann fragt DEVwerft und nennt den Grund.
  - **Eigener Server:** Als Fassung im Netz gilt das zuletzt ausgegebene Paket, sobald eine Adresse eingetragen ist. Dorthin
    veröffentlicht DEVwerft nie von selbst.
- **Grenzen:**
  - Welche Pakete Werkzeuge sind, steht in einer Liste. Ein unbekanntes unter `dependencies` zählt mit und kann einen
    unnötigen Hinweis auslösen. Steht ein ausgeliefertes unter `devDependencies` und bindet es nur eine Einstellungsdatei
    ein, fällt es nicht auf.
  - Pakete, die eine Seite erst im Browser von einer fremden Adresse lädt, und Rust oder Go in WebAssembly sieht niemand.
  - Auf einem eigenen Server zählen auch das Betriebssystem und das Grundabbild nicht mit.
  - Eine Korrektur bringt alles mit, was die Pflege seit der letzten Veröffentlichung erneuert hat, nicht nur die Lücke.
    Der Hinweis am Schalter sagt das.
  - Verglichen wird nur, solange DEVwerft läuft.
- **Folgen:** Neue Ziele zum Veröffentlichen gehen ohne Weiteres mit, weil alles über `prepare` und `go_live` läuft. Neue
  Bauwerkzeuge und Grundgerüste kommen in die Listen in `publish/shipped.rs`. Neue Gründe, die im Dialog ein Ja brauchen,
  gehören auch in `commands::publish::correct`, sonst übergeht sie die Automatik.
