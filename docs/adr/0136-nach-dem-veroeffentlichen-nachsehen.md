# ADR-0136: Nach dem Veröffentlichen online nachsehen, notfalls zurück

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044, ADR-0063 und ADR-0125
- **Kontext:** Nach dem Hochladen verglich DEVwerft nur Titel, CSS und JavaScript. Die Klickwege des Probelaufs liefen
  nur auf dem eigenen Rechner. Eine Fassung, die erst im Netz kaputt ist (absolute Adressen, Verweise auf `localhost`,
  gesperrte Dateien), blieb online, bis jemand anrief.
- **Optionen:** die vorige Fassung aus ihrem Commit neu bauen (dauert Minuten, kann scheitern, ist nicht dasselbe) ·
  jede veröffentlichte Fassung auf dem Rechner aufheben (Platz, und bei Bestehendem fehlt sie) · nur warnen · vor dem
  Übertragen sichern, was sich ändert
- **Entscheidung:**
  - **Ein Ablauf im Kern** (`publish::go_live`): jetzige Fassung ansehen, aufheben, übertragen, neue ansehen, notfalls
    zurück. Ziele bekommen dafür `Host::before` und `Host::restore`.
  - **Der wichtigste Klickweg an der echten Adresse:** der erste aufgehobene Weg (ADR-0125) des veröffentlichten
    Commits, dazu Startseite und ihre Dateien. Ohne Browser bleiben Startseite und Dateien.
  - **Der Besuch hinterlässt nichts.** Der Browser lässt an veröffentlichten Seiten nur lesende Anfragen durch
    (`Manners`), auch keine WebSockets. Spricht das Produkt mit einem Server oder einer Datenbank, geht er nur Wege, die
    bloß nachsehen. Scheitert ein Weg, weil etwas nicht abgeschickt werden durfte, zählt nur die Startseite.
  - **Kaputt ist nur, was zweimal hintereinander scheitert.** Bis zu vier Blicke mit 5, 10 und 20 Sekunden Pause.
    Keine Antwort, ein nicht erreichbarer fremder Server, die alte Startseite oder alte Skripte aus einem
    Zwischenspeicher sind kein Urteil über die Fassung, und es geht nichts zurück.
  - **Zurück nur zu etwas, das unmittelbar vorher lief.** War die vorige gestört, bleibt alles, wie es ist.
    Zurück kommt nur, was der Mensch früher selbst veröffentlicht hat. „Online geht nichts ohne Ja“ gilt also weiter.
  - **Netlify** hebt jede Fassung auf, `restore` stellt um, ohne Guthaben zu kosten. **Webspace:** Dateien, die ersetzt
    oder gelöscht würden, kommen vorher in einen temporären Ordner auf dem Rechner, auch fremde, deren Ersetzen
    erlaubt wurde. Nichts davon liegt auf dem Server herum.
  - **Der Grund bleibt stehen** (`Publication::setback`), bis eine Fassung läuft, und lässt sich als Wunsch zur Reparatur
    abgeben. Darin stehen nur Worte aus dem Klickweg, nie Text von der Seite (ADR-0046).
  - **Kein Festhängen:** Scheiterte genau diese Fassung schon einmal, bietet das Fenster „Online lassen, auch wenn die
    Prüfung wieder scheitert“ an. Das Nachsehen lässt sich anhalten, die neue Fassung bleibt dann.
- **Grenzen:** Während des Nachsehens ist die neue Fassung schon öffentlich. Endet DEVwerft in dieser Zeit, bleibt sie.
  Bricht schon die Übertragung ab, geht nichts zurück, wie bisher hilft ein neuer Versuch. Geprüft wird ein Weg, nicht
  alle, und nur in Breite des Rechners. Anfragen aus Web Workern und lesende Adressen, die trotzdem etwas ändern,
  erkennt der Schutz nicht. Verweist eine Fassung dauerhaft auf einen fremden Server, den es nicht gibt, gilt das als
  Störung. Produkte mit eigenem Server gehen als Paket hinaus und sind nicht betroffen. Geprüft gegen einen
  nachgebauten Webspace und ein nachgebautes Netlify, nicht gegen echte Anbieter.
- **Folgen:** Eine neue Fassung zu veröffentlichen dauert einige Sekunden länger. Neue Ziele brauchen `before` und
  `restore`. Neue Wege, die veröffentlichte Seiten im Browser öffnen, setzen `Browser::manners`.
