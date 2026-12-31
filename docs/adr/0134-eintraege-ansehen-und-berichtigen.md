# ADR-0134: Einträge eines Produkts ansehen und berichtigen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0064 und ADR-0069
- **Kontext:** DEVwerft sichert die Daten der Produkte mit eigener Datenbank, zeigt sie aber nicht. Wer einen
  Tippfehler berichtigen wollte und im Produkt keine Funktion dafür hatte, brauchte einen Wunsch an den Agenten.
- **Optionen:** ein fremdes Programm für SQLite empfehlen (zeigt Passwort-Prüfsummen, kennt keine Kopie davor) · das
  Produkt selbst eine Verwaltungsseite bauen lassen (kostet jedes Mal, und im Netz wäre sie ein Angriffsziel) · die
  Einträge in DEVwerft zeigen, gelesen über SQLite selbst
- **Entscheidung:** Die Einträge stehen in „Mein Produkt“ (`vault::table`, Befehle `records_*`).
  - **Nur am eigenen Rechner.** Handy, Aufträge an Agenten und Fehlerprotokoll bekommen keine Einträge. Meldungen
    nennen deshalb weder Werte noch Zeilen.
  - **Geheimes verlässt den Kern nicht.** Tabellen für Konten, Anmeldungen und Verwaltung fehlen ganz.
    Gehört ein Eintrag zu einem Konto, steht dort dessen E-Mail-Adresse. Spalten, deren
    Name nach Passwort, Schlüssel oder Anmeldung klingt, werden weder gezeigt noch durchsucht noch sortiert. Im Zweifel
    bleibt eine Spalte verborgen, die Oberfläche kann das nicht aufheben.
  - **Die Regeln der Datenbank gelten.** Geschrieben wird mit eingeschalteten Verweisen, Prüfregeln und Triggern. Ein
    Datum behält seine Schreibweise, weil die Datenbank selbst jedes annähme und das Produkt daran scheiterte.
    Kennungen, Verweise, berechnete Felder und Dateien lassen sich nur ansehen.
  - **Nichts wird blind überschrieben.** Wer ändert, nennt die Prüfsumme des Eintrags, wie er ihn gesehen hat. Hat das
    Produkt ihn inzwischen geändert oder die Zeilennummer neu vergeben, geschieht nichts.
  - **Kopie vor der ersten Änderung.** Sie gilt 15 Minuten, solange keine andere dazukam. Eine je Klick verdrängte bei
    30 Kopien nach 30 Klicks alle früheren Stände. Scheitert die Kopie, wird nicht geändert.
  - **Löschen sagt vorher, was mitgeht.** DEVwerft löscht dafür in einer Transaktion, zählt und nimmt alles zurück.
  - **Neben dem laufenden Produkt, nicht neben dem Agenten.** SQLite regelt gleichzeitige Zugriffe. Während ein Agent
    arbeitet, geht nur Ansehen, sonst träfe eine Änderung auf einen halben Umbau.
  - **Verständliche Namen** kommen aus einer Wortliste der Oberfläche, denn Agenten benennen Tabellen englisch.
- **Grenzen:** Nur Produkte aus den Bausteinen „Daten“ und „Anmeldung“ auf diesem Rechner, nicht Daten im Browser oder
  auf dem Server. Geheimes wird am Namen erkannt; nennt ein Agent eine Spalte mit Passwörtern anders, erscheint sie.
  Regeln, die nur im Code des Produkts stehen, kennt DEVwerft nicht, auch ein Feld wie `updated_at` bleibt stehen.
  Tabellen ohne Zeilennummer (`WITHOUT ROWID`) lassen sich nur ansehen. Unbekannte Spaltennamen bleiben englisch.
  Wer zu einer Kopie zurückgeht, verliert auch, was seitdem dazukam. Neue Einträge legt man im Produkt an.
- **Folgen:** Wer Einträge an anderer Stelle braucht, etwa zum Ausführen, nimmt `Records` und gibt sie nie an Code
  weiter, der Aufträge baut. Neue Tabellen der Bausteine für Konten kommen in `NOT_ENTRIES` oder `GROUP_TABLES`.
- **Quellen:** [SQLite: PRAGMA foreign_keys](https://www.sqlite.org/pragma.html#pragma_foreign_keys),
  [SQLite: Rowid Tables](https://www.sqlite.org/rowidtable.html),
  [SQLite: Defense Against The Dark Arts](https://www.sqlite.org/security.html)
