# ADR-0043: Agenten abgeschottet arbeiten lassen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0002, ADR-0012, ADR-0019 und ADR-0039
- **Kontext:** Agenten liefen mit allen Rechten des Nutzers. Ein Irrtum oder eine untergeschobene
  Anweisung aus dem Netz reichte, um SSH-Schlüssel zu lesen oder fremde Ordner zu löschen. Der
  Schutz muss für Einsteiger ohne Einrichtung wirken, also auch ohne Docker oder Podman.
- **Entscheidung:**
  - **Mittel des Betriebssystems statt Container.** Container bräuchten eine Installation, ein
    Abbild je Agent und eine eigene Anmeldung darin. Stattdessen, geprüft durch Ausprobieren:

    | System | Umsetzung | Anzeige |
    |---|---|---|
    | Linux | bubblewrap (kommt mit WebKitGTK, ohne das die App nicht läuft) | Geschützt |
    | Linux, wenn bubblewrap gesperrt ist (z. B. Ubuntu 24.04) | Landlock und seccomp | Geschützt |
    | macOS | Seatbelt (`sandbox-exec`) | Geschützt |
    | Windows ohne Einrichtung (ADR-0090), alte Kernel | nur geheime Umgebungsvariablen entfernen | Teilweise geschützt |

  - **Es zählt, was erlaubt ist.** Lesen und schreiben: Projekt, zugehöriger Git-Ordner, eigene
    Ordner des Agenten (Anmeldung, Verlauf). Nur lesen: Systemordner und bekannte Werkzeugordner
    (`~/.nvm`, `~/.cargo`, Ordner aus `PATH` …). Alles andere fehlt: `~/.ssh`, Browserdaten,
    andere Projekte, Schlüsselbund, SSH-Agent, Docker. Bekannte Ablagen für Zugangsdaten bleiben
    auch dann verborgen, wenn sie in einem erlaubten Ordner liegen.
  - **Auch Code vom Agenten ist abgeschottet:** Tests und Builds, die die App selbst ausführt.
    Pushen und Pull Requests macht weiter die App außerhalb, mit Tokens, die der Agent nie sieht.
  - **Kein Weg nach draußen über später:** `.git/hooks`, `.git/config` und die Einstellungen von
    Claude Code und Codex sind nur lesbar. Pakete landen in einem eigenen Zwischenspeicher, nicht
    in dem des Nutzers. Verweist eine Arbeitskopie auf ein Repository, muss es zurückverweisen.
  - **Planung** (`ReadOnly`) macht auch das Projekt schreibgeschützt.
  - **Codex** sperrt seine Befehle selbst ein. Mit bubblewrap laufen beide ineinander; in Landlock
    und Seatbelt geht das nicht, dort ersetzt die Abschottung der App die von Codex. Nachtrag
    (2026-12-23, ADR-0059): Auch bubblewrap lässt sich nicht überall verschachteln, etwa unter Ubuntu
    ab 24.04. Die App probiert es deshalb aus.
  - **Einstellungen je Projekt** (`sandbox.json` im Konfigordner): abschalten, weitere Ordner
    erlauben. Der Benutzerordner und Ordner mit Zugangsdaten werden abgelehnt. Ohne Eintrag oder
    bei unlesbarer Datei ist der Schutz an.
  - **Ein Einstieg:** `sandbox::command`. Die App schaltet den Schutz beim Start einmal ein; neue
    Aufrufer müssen nichts durchreichen.
- **Folgen und Grenzen:**
  - Das Netz bleibt offen, weil Agenten ihr Modell und Pakete erreichen müssen. Ein Agent kann
    also Inhalte des Projekts verschicken. Regeln je Projekt bräuchten einen filternden Proxy.
  - Der Agent sieht seine eigene Anmeldung und eine `.env` im Projekt.
  - Mit Landlock sind Hooks und Git-Einstellungen im Projekt nicht schreibgeschützt, und Programme,
    die Unix-Sockets anlegen, scheitern.
  - Agenten aktualisieren sich abgeschottet nicht selbst. `git push`, `git config`, `sudo` und
    `docker` funktionieren für sie nicht.
  - Eingebautes Terminal und „Produkt öffnen“ laufen ohne Abschottung: Dort startet der Mensch.
- **Nachtrag (2026-12-24, ADR-0090):** Windows hat jetzt ebenfalls den vollen Schutz, über eigene Konten
  statt WSL2 oder Container. Das Netz lässt sich je Projekt auf erlaubte Ziele begrenzen. Die Tests der
  Abschottung laufen auch auf einem echten Mac. Dort ließ sich `.git` umbenennen und damit der Schutz
  der Hooks umgehen, das ist geschlossen.
