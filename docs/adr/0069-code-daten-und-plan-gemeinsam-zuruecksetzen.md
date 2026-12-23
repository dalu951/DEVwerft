# ADR-0069: Code, Daten und Plan gemeinsam zurücksetzen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0039, ADR-0043 und ADR-0064
- **Kontext:** „Du kannst immer zurück“ galt nur für den Code. Der Plan zeigte spätere Schritte weiter
  als fertig, und seit den Bausteinen mit Datenbank passte alter Code nicht mehr zur neuen Form der
  Daten. Außerdem lagen die echten Einträge im Projekt und damit in Reichweite des Agenten, samt den
  Kopien, die das Produkt selbst anlegt.
- **Entscheidung:**
  - **Datenkopien außerhalb des Projekts (`vault`):** Vor jeder Arbeit eines Agenten, vor jeder
    Übernahme und vor jedem Zurückgehen kopiert DEVwerft den Ordner `data/` in den Datenordner der
    App (`produktdaten`). Die Datenbank geht über die Kopierfunktion von SQLite, das klappt auch im
    laufenden Betrieb. Unverändertes wird nicht doppelt kopiert. Es bleiben 30 Kopien und höchstens
    2 GB; zuerst gehen Kopien, für deren Form der Datenbank es eine neuere gibt.
  - **Agenten kommen nicht heran:** Der Ordner der Kopien ist in jeder Stufe der Abschottung gesperrt.
    Mit bubblewrap und unter macOS sieht der Agent auch das echte `data/` nicht. Landlock kann in einem
    erlaubten Ordner nichts ausnehmen, dort schützen Auftrag, `AGENTS.md` und die Kopie.
  - **Umstellungen zuerst an der Kopie (`journey::rehearse`):** Bringt ein geprüfter Schritt neue
    Migrationen mit, führt `openDatabase` des Produkts sie abgeschottet an einer Kopie der echten
    Daten aus. Bricht das ab oder verliert eine Tabelle Zeilen, wird der Schritt verworfen und der Agent
    erfährt den Grund. Das Produkt selbst startet dabei nicht, es könnte mit echten Einträgen schon
    etwas auslösen. Die echte Datenbank stellt erst der nächste Start des Produkts um.
  - **Die Form entscheidet, welche Daten passen (`journey::travel`):** Verglichen werden die in der
    Datenbank vermerkten Migrationen samt Prüfsumme mit denen im gewählten Stand. Passen die jetzigen
    Daten, bleiben sie, damit seitdem Eingetragenes nicht verschwindet. Sonst schlägt DEVwerft die neueste
    passende Kopie vor. Gibt es keine, beginnt das Produkt leer. Der Mensch sieht das vorher und kann
    anders wählen.
  - **Der Plan geht mit (`roadmap::rewind`):** Was im gewählten Stand nicht fertig war, ist wieder offen
    oder wird auf Wunsch weggelassen. Später Geplantes bleibt. Damit der Abgleich mit Git (ADR-0013)
    erledigte Commits nicht erneut zählt, nennt der Commit die Aufgaben mit `Roadmap-Reopened:`. Danach
    ruht der Weg, bis jemand „Weiter“ drückt.
  - **Alles oder nichts:** Läuft das Produkt noch oder lehnt ein Hook den Commit ab, bleiben Code, Daten
    und Plan, wie sie waren. Der Rückweg ist derselbe Weg nach vorn.
- **Verworfen:**
  - *Kopien im Repository:* Persönliche Einträge gerieten in den Verlauf und beim Pushen ins Netz.
  - *Daten immer mit zurücksetzen:* Neue Einträge verschwänden ohne Not aus dem Produkt.
  - *Rückwärts-Migrationen:* Der Agent müsste zu jeder Änderung eine zweite schreiben, die niemand
    ausprobiert, und gelöschte Spalten kämen trotzdem nicht zurück.
  - *SQLite über Node.js:* Kopieren und Zurückholen hingen dann an Code aus dem Projekt.
- **Grenzen:** Gilt für Produkte aus den Bausteinen „Daten“ und „Anmeldung“ auf diesem Rechner. Daten im
  Browser, in einem Dienst oder auf dem eigenen Server gehören nicht dazu. Ohne Abschottung (unter
  Windows oder abgeschaltet) könnte ein Agent die Kopien erreichen. Die Kopien sind nicht verschlüsselt
  und bleiben auch, wenn die Begleitung endet. Hat ein Agent `openDatabase` umgebaut, entfällt die Probe
  an der Kopie. Dass Inhalte innerhalb einer Zeile stimmen, prüft sie nicht.
- **Quellen:** [SQLite: Online Backup API](https://www.sqlite.org/backup.html),
  [SQLite: Write-Ahead Logging](https://www.sqlite.org/wal.html)
