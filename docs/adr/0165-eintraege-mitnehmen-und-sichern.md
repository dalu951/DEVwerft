# ADR-0165: Einträge mitnehmen und auf dem eigenen Server sichern

- **Status:** angenommen (2026-12-31), ergänzt ADR-0069 und ADR-0163
- **Kontext:** Ein Produkt auf dem eigenen Server begann immer leer, auch wenn auf dem Rechner schon Einträge standen. Auf
  dem Server gab es nur die Sicherung vom letzten Wechsel. Wer dort versehentlich etwas löschte oder den Server verlor,
  hatte keinen Weg zurück.
- **Optionen:** Sicherungen des Anbieters (kosten extra, gelten für den ganzen Server, DEVwerft sieht sie nicht) · das
  Produkt sichert sich selbst (ein Fehler oder Einbruch im Produkt träfe auch die Kopien) · ein Zeitplan im
  Betriebssystem des Servers (läuft außerhalb von `/opt/devwerft`, jede Distribution anders) · DEVwerft kopiert vom Rechner
  aus (nur, solange er läuft) · ein eigener Dienst neben dem Produkt
- **Entscheidung:** ein zweiter Dienst `kopien` in derselben `compose.yaml`. Er benutzt das Abbild des Produkts und führt
  `publish/server/kopien.cjs` aus, das DEVwerft bei jedem Aufruf mitschickt.
  - **Getrennt vom Produkt.** Die Kopien liegen in einem eigenen Datenbereich, den das Produkt nicht erreicht. Der Dienst
    läuft ohne Netz und ohne Sonderrechte.
  - **Geprüft, dann gezählt.** Einmal am Tag entsteht eine Kopie der Datenbank mit den Mitteln von SQLite, dazu alle Fotos und
    Dateien. Unveränderte teilen sich die Kopien. Erst nach der Prüfung der Datenbank bekommt die Kopie ihren Namen. Scheitert
    sie, bleibt die letzte gute, und die Karte in „Mein Produkt“ nennt den Grund.
  - **Sichtbare Regel.** Auf dem Server bleiben 7 tägliche Kopien, je eine aus den 4 Wochen davor und die letzten 3, die beim
    Zurückholen oder Mitnehmen entstanden. Auf dem Rechner gilt die Grenze der Datenkopien aus ADR-0069. Die Regel steht bei den
    Kopien, `KEEP` und der Text `publish.copies.rule` ändern sich gemeinsam.
  - **Auch auf dem Rechner.** Läuft DEVwerft, holt es höchstens alle 20 Stunden die neueste Kopie nach
    `produktdaten/server`. Dort kommen Agenten nicht heran. Weil darin Daten anderer Menschen stehen, sagt die Karte das und
    lässt es abschalten.
  - **Zurückholen mit Probe.** Zuerst startet das Produkt auf dem Server ohne Netz mit der gewählten Kopie. Läuft es damit
    nicht, ändert sich nichts. Sonst hält der Server das Produkt an, hebt den jetzigen Stand auf, auch einen beschädigten, und
    tauscht die Einträge. Antwortet es danach nicht, kommt der Stand von vorher zurück. Alte Anmeldungen gelten nicht
    wieder, und Nachrichten von damals gehen kein zweites Mal hinaus.
  - **Mitnehmen nur auf leeren Boden.** Gibt es auf dem Server noch keine Einträge, fragt DEVwerft vor dem ersten Mal: leer
    beginnen, die Einträge von diesem Rechner oder die letzte Kopie vom bisherigen Server. Vorausgewählt ist nichts. Der
    Server prüft vor dem Ausprobieren und vor dem Wechsel selbst noch einmal, ob es Einträge gibt, und lehnt dann ab.
- **Grenzen:**
  - Kopien auf dem Server helfen nicht, wenn der Server selbst verloren geht. Dann zählt die letzte auf dem Rechner, und die
    ist so alt wie das letzte Verbinden.
  - Die Kopien auf dem Rechner sind unverschlüsselt, wie die anderen Datenkopien.
  - Eine Kopie aus der Zeit vor einem Umbau der Datenbank passt nur, wenn das Produkt sie selbst auf den neuen Stand bringt.
    Sonst lehnt die Probe sie ab, und es bleibt beim jetzigen Stand.
  - Beim Zurückholen ist das Produkt einige Sekunden nicht zu erreichen, und alle melden sich neu an.
  - Mitgenommene Einträge packt DEVwerft im Arbeitsspeicher. Sehr viele Fotos brauchen dort entsprechend Platz.
  - Rechner und Server gleichen sich danach nicht ab. Es bleiben zwei Bestände.
  - Produkte, die schon auf einem Server stehen, bekommen die täglichen Kopien mit der nächsten Veröffentlichung.
  - Geprüft an leeren Servern in Docker, nie bei einem echten Anbieter.
- **Folgen:** Neue Tabellen in den Bausteinen, die beim Zurückholen etwas auslösen könnten, etwa ausstehende Sendungen,
  gehören in `fill` in `kopien.cjs`. `scripts/server-kopien.test.mjs` prüft das Programm ohne Server, der Lauf aus ADR-0163
  den ganzen Weg.
