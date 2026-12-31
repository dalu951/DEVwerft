# ADR-0150: Fehler im Betrieb selbst reparieren

- **Status:** angenommen (2026-12-31), ergänzt ADR-0073, nutzt ADR-0012, ADR-0039, ADR-0046, ADR-0079 und ADR-0081
- **Kontext:** Der Wächter sagt, dass ein Produkt gestört ist. Woran es liegt, muss der Mensch herausfinden, und die
  Reparatur ist ein gewöhnlicher Wunsch: Sie wird geplant wie eine neue Funktion, und niemand sieht der Meldung an, dass
  die Korrektur längst fertig ist.
- **Optionen:** eine Automation auf das Ereignis „gestört“ (ADR-0139; kennt weder die Fehlerliste noch Versuche und
  Endkontrolle) · bei jedem Fehler von selbst einen Wunsch einreichen (keine Grenze je Fehler) · ein eigener Schritt im
  Weg zum Produkt
- **Entscheidung:**
  - **Erst Ursachen ohne Code** (`uptime::Cause`). Führt der Name nirgendwohin oder ist die Domain abgelaufen, liegt es an
    der Adresse. Meldet ein Anbieter für Seiten einen Fehler ab 500, ist er gestört. Bei 403, 404 und 410 fehlen dort die
    Dateien, nur dann hilft der Knopf für die letzte Fassung. Geht gar kein Name, hat dieser Rechner kein Netz, und es
    zählt nicht als Störung. Alles andere heißt weiter unklar. Auf einem eigenen Server kann jeder Fehler auch vom
    Programm kommen, dort wird nichts dem Anbieter zugeschrieben. Dafür fragt der Wächter die Fehlerliste jetzt auch ab,
    wenn die Startseite selbst einen Fehler meldet.
  - **Ein gemeldeter Fehler ist eine eigene Arbeit** (`journey::Mending`). Der geführte Ablauf verlangt zuerst einen Test,
    der scheitert, dann Umsetzung, Review und alle Prüfungen. Danach läuft die ganze Endkontrolle. Erst wenn sie
    bestanden ist, heißt es „Die Korrektur liegt bereit“. In die Roadmap kommt davon nichts, der Commit heißt `fix: …`.
  - **Höchstens zwei Versuche je Fehler.** Gleiche Art in derselben Datei ist ein Fehler, denn Zeilen wandern mit jeder
    Änderung. Eine Unterbrechung durch Nutzungsgrenze, Netz, Budget oder Anhalten ist kein Versuch. Tritt ein behobener
    Fehler in der neuen Fassung wieder auf, zählen die Versuche weiter. Nur eine Bitte des Menschen beginnt von vorn.
  - **Von selbst nur mit Schalter** (`Journey::mends`), je Produkt und ab Werk aus, weil es Kontingent kostet. Es gelten
    Budget, Arbeitszeiten, die angehaltene Automatik und die Regeln für Läufe ohne Aufsicht. Mehr als fünf neue Fehler
    am Tag nimmt sich DEVwerft nicht von selbst vor, die häufigsten zuerst.
  - **Online geht nichts ohne Klick.** Die Karte hat einen Knopf, er bereitet die neue Fassung nur vor. Solange der Agent
    arbeitet, steht der Fehler nicht unter „Wartet auf dich“, danach die fertige Korrektur.
  - **Angaben vom Server bleiben fremd.** Sie sind auf feste Muster und wirklich vorhandene Dateien beschränkt
    (`uptime::genuine`) und stehen im Auftrag trotzdem als fremder Text (`foreign::Source::Fault`).
- **Grenzen:**
  - Fehlerlisten gibt es nur von Produkten mit Anmeldung auf dem eigenen Server. Abstürze im Browser der Besucher und in
    reinen Seiten sieht niemand.
  - Der Agent kennt Art, Stelle und Adresse, nicht die Meldung oder die Eingabe. Lässt sich der Fehler damit nicht
    nachstellen, gibt er nach zwei Versuchen auf.
  - Läuft auf dem Server eine ältere Fassung als hier, kann der Fehler hier schon behoben sein. Auch dann scheitert der
    Test nicht, und DEVwerft gibt auf.
  - Um einen verlorenen Namen von fehlendem Netz zu unterscheiden, fragt der Rechner seinen Namensdienst nach
    `example.com`. Hinter einem Proxy entfällt das Urteil.
  - Dass eine Domain abgelaufen ist, weiß der Wächter nur, wenn die Abfrage bei der Vergabestelle eingeschaltet ist.
- **Folgen:** Neue Gründe des Wächters bekommen eine `Cause` und einen Satz dazu, was hilft. Wer den Hauptstand
  zurücksetzt, ruft `Journey::unmend`, sonst gilt eine Korrektur als bereit, die nicht mehr da ist.
