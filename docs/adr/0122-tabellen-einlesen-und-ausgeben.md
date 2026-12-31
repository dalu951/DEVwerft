# ADR-0122: Produkte lesen Tabellen aus Excel ein und geben sie wieder aus

- **Status:** angenommen (2026-12-31), ergänzt ADR-0064 und ADR-0108
- **Kontext:** Wer mit einem Produkt beginnt, hat seine Daten meist schon in einer Excel-Liste. Die Bausteine
  „Daten“ und „Anmeldung“ nahmen nur einzelne Einträge an und gaben nichts wieder heraus.
- **Entscheidung:**
  - **CSV statt Excel-Datei.** Eine Excel-Datei zu lesen hieße ein großes fremdes Paket oder viel eigener Code,
    und die Bausteine kommen ohne Pakete aus. Wer trotzdem eine wählt, liest, wie er sie als CSV speichert.
  - **Die Seite liest, der Server entscheidet.** `public/table.js` erkennt Zeichensatz (UTF-8, UTF-16,
    Windows-1252), Trennzeichen, Zahlen und Daten. Der Server prüft jede Zeile mit derselben Prüfung wie einen
    einzelnen Eintrag (`tableRows` in `server/check.js`) und speichert alles in einer Transaktion oder nichts.
    Vor dem Übernehmen fragt die Seite ihn mit `check` nur nach den Fehlern.
  - **Mehrdeutiges:** „1.234“ kann beides heißen. Steht ein Komma zwischen den Spalten, gilt der Punkt als
    Dezimalzeichen, sonst das Komma. Daten mit Schrägstrich lehnt die Seite ab, Tag und Monat wären geraten.
    Die Vorschau zeigt, wie ein Wert verstanden wurde.
  - **Ausgeben im Browser:** Die Datei entsteht aus der Liste, die gerade zu sehen ist. So braucht es keine
    weitere Adresse, die Zugriffsrechte prüfen müsste, und niemand bekommt mehr, als er ohnehin sieht.
  - **Formeln entschärfen:** Text mit `=`, `+`, `-`, `@` oder Steuerzeichen am Anfang bekommt ein `'` davor,
    wie OWASP es empfiehlt. Beim Einlesen fällt es weg, der Rückweg ist verlustfrei. Zahlen bleiben Zahlen.
  - **Spalten an einer Stelle:** `public/columns.js`. Agenten ergänzen dort neue Felder und erfinden das
    Einlesen nicht neu, das steht in der `AGENTS.md` der Produkte.
  - **Nichts doppelt:** Was in allen übernommenen Spalten gleich schon da ist, bleibt weg, und die Seite sagt es.
- **Verworfen:**
  - *Fehlerhafte Zeilen überspringen:* bequem, aber dann fehlen Einträge, und niemand merkt es.
  - *Ausgeben über eine Adresse des Servers:* Der Fremdenblick (ADR-0053) beurteilt nur JSON und könnte sie nicht prüfen.
- **Grenzen:** Höchstens 5000 Zeilen und 1 MB auf einmal. Vorhandene Einträge werden nicht aktualisiert, nur neue
  angelegt, und ein Einlesen lässt sich nicht mit einem Klick zurücknehmen. Telefonnummern mit `+` zeigt Excel mit
  dem `'` davor. Produkte, die es schon gibt, behalten ihre Kopie des Bausteins. Geprüft mit Dateien aus LibreOffice
  in der Schreibweise von deutschem Excel, nicht mit Excel selbst.
- **Quelle:** [OWASP: CSV Injection](https://owasp.org/www-community/attacks/CSV_Injection)
