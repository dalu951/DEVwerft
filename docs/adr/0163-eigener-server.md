# ADR-0163: Produkte per Klick auf den eigenen Server

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044, ADR-0064, ADR-0136 und ADR-0162
- **Kontext:** Produkte mit Anmeldung bekamen bisher nur einen Ordner. Wer sie online haben wollte, musste Docker
  einrichten, Dateien kopieren und Befehle tippen. Eine kaputte Fassung ersetzte dort die laufende, und niemand prüfte
  sie. Genau die Produkte, für die sich ein Server lohnt, kamen so bei Einsteigern nie ins Netz.
- **Optionen:** den Ordner wie bisher (die Lücke) · eine fertige Plattform wie Coolify oder Dokku auf dem Server
  einrichten (braucht viel Speicher, bringt eine eigene Oberfläche und eigene Konten mit) · das Abbild auf dem Rechner
  bauen und übertragen (Docker auf jedem Rechner, andere Prozessoren) · ein eigenes Programm auf dem Server (müsste
  selbst gepflegt werden) · ein Skript, das bei jedem Aufruf über SSH mitgeht und dort nichts zurücklässt
- **Entscheidung:** das Skript (`publish/server/server.sh`), geführt von `publish::server`.
  - **Schlüssel des Servers zuerst.** `greet` holt ihn, ohne Namen oder Passwort zu senden. Der Mensch bestätigt ihn,
    danach geht das Passwort nur noch an genau diesen Schlüssel. Es liegt im Schlüsselbund und erreicht `sudo` über die
    Eingabe, nie über die Befehlszeile.
  - **Erst ansehen, dann ändern.** Der Blick zeigt System, Docker, belegte Ports mit dem Programm dahinter, Platz und wohin
    die Adresse zeigt. Vor jeder Übertragung geschieht das noch einmal. Docker kommt nur nach einem eigenen Klick, aus den
    Paketquellen von Docker, und ohne vorhandene Pakete zu entfernen.
  - **Bauen, ausprobieren, dann wechseln.** Die neue Fassung entsteht neben der laufenden. Dann startet sie mit einer Kopie
    der Einträge, ohne Netz und ohne Postfach. Erst wenn sie antwortet und das Zertifikat da ist, wird gewechselt. Vorher
    entsteht eine Sicherung der Einträge. Startet sie nicht, macht der Server den Wechsel selbst rückgängig.
  - **Zurück ohne Verlust.** Scheitert der Blick an der echten Adresse (ADR-0136), kommt die vorige Fassung wieder. Was
    Menschen inzwischen eingetragen haben, bleibt. Nur wenn die neue Fassung die Datenbank umgebaut hat, gilt die
    Sicherung, und das Ersetzte bleibt daneben liegen.
  - **Abgerissene Verbindung:** Wechsel, Zurück und Offline laufen auf dem Server zu Ende und lassen sich wiederholen.
    DEVwerft fragt nach, wie es ausging. Eine Sperre hält zwei Übertragungen auseinander.
  - **Eigene Startdatei.** DEVwerft schreibt `compose.yaml` selbst und übernimmt aus der des Produkts nur
    Umgebungsvariablen. Sonst könnte Code eines Agenten mit vollen Rechten an den ganzen Server. Alles andere darin
    hält auf, dann bleibt der Ordner. Der Container läuft ohne Sonderrechte.
  - **Andere bleiben unberührt.** Alles liegt unter `/opt/devwerft` und heißt `dw-…`. Mehrere Produkte teilen sich einen
    Eingang (Caddy). Liegt unter der Adresse schon ein anderes Produkt, hält DEVwerft an und ersetzt es nicht. Erkannt
    wird ein Produkt an seinem ersten Commit, auch von einem anderen Rechner aus.
  - **Nichts von selbst.** Sicherheitskorrekturen liegen bereit und gehen mit einem Klick auf den Server, nie ohne.
- **Grenzen:**
  - Anmelden geht nur mit Passwort, nicht mit einem SSH-Schlüssel. Verlangt der Server zuerst ein neues Passwort, setzt es
    der Mensch bei seinem Anbieter.
  - Docker richtet DEVwerft auf Debian, Ubuntu, Fedora, CentOS, RHEL, Rocky und AlmaLinux ein, sonst muss es schon da sein.
  - Beim Wechsel ist das Produkt einige Sekunden nicht zu erreichen. Sehr kleine Server können beim Bauen zu wenig
    Arbeitsspeicher haben, dann bleibt die laufende Fassung.
  - Entwürfe gibt es dort nicht: Zwei Fassungen an denselben Einträgen vertragen sich nicht.
  - Ein von Hand gestartetes Paket übernimmt DEVwerft nicht, es belegt die Ports. Einträge vom Rechner gehen noch nicht mit.
  - Produkte auf demselben Server können einander im Netz von Docker erreichen.
  - Geprüft an leeren Servern in Docker mit dem eigenen Zertifikat von Caddy, nie bei einem echten Anbieter und nie gegen
    Let's Encrypt.
- **Folgen:** Der Wächter auf dem Server und das Mitnehmen von Einträgen bauen auf `server.sh` auf. Neue Befehle dort
  müssen sich wiederholen lassen, sobald sie etwas an der laufenden Fassung ändern. Ändert sich das Skript, läuft
  `cargo test -p devwerft-core --test publish_server_docker -- --ignored` (Linux mit Docker, rund eine Minute), in der CI
  als eigener Lauf `server`.
