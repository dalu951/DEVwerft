# ADR-0164: Kleiner Wächter auf dem eigenen Server

- **Status:** angenommen (2026-12-31), ergänzt ADR-0073, ADR-0140 und ADR-0163
- **Kontext:** Ob ein veröffentlichtes Produkt läuft, sieht DEVwerft nur, solange der Rechner an ist (ADR-0073). Fällt
  es nachts aus, merken es zuerst die Menschen, die es benutzen. Auf dem eigenen Server ist seit ADR-0163 ein Platz, an
  dem rund um die Uhr jemand nachsehen kann. Docker startet ein Programm zwar neu, wenn es endet. Hängt es nur, geschieht
  nichts, und Bescheid sagt Docker nie.
- **Optionen:** ein fremder Überwachungsdienst (Konto bei Dritten, sieht die Adresse) · ein fertiges Programm wie Uptime
  Kuma (eigene Oberfläche, eigener Zugang von außen) · ein Zeitplan auf dem Server selbst (Cron und systemd sind nicht
  überall gleich, für E-Mails bräuchte es trotzdem ein Programm) · ein Healthcheck im Container des Produkts (startet
  allein nichts neu und meldet nichts) · ein eigener kleiner Container
- **Entscheidung:** ein Container `dw-wache` je Server mit einem kurzen Programm von DEVwerft
  (`publish/server/guard/wache.mjs`), der auf alle Produkte dort aufpasst, die ihn wollen.
  - **Nur auf Klick.** Er wird in der Karte „Läuft es noch?“ eingerichtet, geändert und ausgeschaltet. Danach bekommt er
    mit jeder Übertragung die Fassung, die zu DEVwerft passt. Offline nehmen entfernt ihn mit.
  - **Was eine Störung ist:** Das Programm ist abgestürzt, oder es antwortet dreimal hintereinander nicht. Vorbei ist sie
    nach vier guten Blicken, das sind zwei Minuten. Ständige Abstürze sind deshalb eine einzige Störung.
  - **Einmal neu starten.** Bei einem Absturz tut das schon Docker. Antwortet das Produkt nicht, startet der Wächter es
    neu, je Störung einmal. Hilft das nicht, ändert er nichts weiter.
  - **Höchstens eine Nachricht je Störung,** entweder „läuft wieder“ oder nach zehn Minuten „ist ausgefallen“. Dass sie
    hinausgeht, steht auf der Platte, bevor der Mailserver sie bekommt, so überlebt das auch einen Absturz des Wächters.
    Weitere kurze Ausfälle innerhalb von 24 Stunden stehen nur im Verlauf. Lehnt der Mailserver ab, versucht er es einen
    Tag lang alle zehn Minuten.
  - **Dasselbe Postfach wie das Produkt** (ADR-0140). Er liest die Angaben aus dem laufenden Container und verschickt mit
    demselben `mail.js`, immer in der Fassung von DEVwerft. Der Empfänger wird in DEVwerft eingetragen. Eine Probe zeigt,
    ob es klappt.
  - **Übertragungen stören sich nicht.** Vor jedem Urteil und jedem Neustart nimmt er die Sperre aus `server.sh`. Ist sie
    belegt, hält er still. Ein neuer Container beginnt ohne Vorgeschichte.
  - **Kein neuer Zugang.** Er hört auf keinem Port. Den Verlauf holt DEVwerft über die bestehende Verbindung: beim
    Verbinden, auf Klick und alle sechs Stunden, dabei wird nur gelesen. Lehnt der Server den Zugang ab, versucht es
    DEVwerft nicht von selbst noch einmal, sonst sperrt er womöglich den Rechner aus.
  - **Rechte.** Wer Docker steuert, hat den ganzen Server in der Hand. Deshalb läuft im Container nur Code von DEVwerft auf
    dem amtlichen Abbild von Node.js, nie etwas aus einem Produkt. Vom Produkt liest er nur den Antwortcode. Das
    Dateisystem ist schreibgeschützt bis auf seinen eigenen Stand. Die Karte sagt vor dem Einrichten, dass er volle Rechte
    über Docker braucht.
- **Verworfen:** das Netz `devwerft-web` für den Wächter. Es verschwindet mit dem letzten Produkt, und Docker könnte es
  nicht entfernen, solange er daran hängt. Er benutzt das Netz des Servers und öffnet dort nichts.
- **Grenzen:**
  - Fällt der ganze Server aus, kann er nichts melden. Danach steht die Lücke im Verlauf. Die Karte sagt das.
  - Er sieht nach dem Produkt selbst, nicht nach Adresse, Zertifikat und Eingang. Das tut weiterhin DEVwerft vom Rechner
    aus.
  - Wer das Produkt auf dem Server von Hand anhält, dem startet er es wieder. Vorher ausschalten.
  - Ohne eingetragenes Postfach startet er nur neu und führt den Verlauf.
  - Solange auf dem Server eine Fassung gebaut wird, urteilt er über kein Produkt.
  - Geprüft an einem leeren Debian in Docker mit nachgebautem Postfach, nie bei einem echten Anbieter.
- **Folgen:** Neue Befehle in `server.sh`, die ein Produkt absichtlich anhalten, müssen die Sperre halten. Ändert sich
  `guard/`, laufen `npx vitest run scripts/server-guard.test.mjs` und der Durchlauf in `publish_server_docker.rs`.
