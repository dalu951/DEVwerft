# ADR-0084: Vier weitere Paketwelten und ein Autopilot auf dem neuesten Stand

- **Status:** angenommen (2026-12-24), ergänzt ADR-0009, ADR-0028 und ADR-0052, stützt sich auf ADR-0043
- **Kontext:** Python, Yarn, PHP und Ruby erkannte die Repo-Pflege nur und verwies auf die CI. Der
  Autopilot prüfte den zuletzt geholten Stand, also womöglich einen alten. Erzeugte Workflows nannten
  `@v4` und `@latest`: Beides kann über Nacht auf anderen Code zeigen, und die Wartefrist galt dort
  nicht. Und niemand merkte, wenn `AGENTS.md` Befehle nennt, die es nicht mehr gibt.
- **Entscheidung:**
  - **Probeordner (`care::packages::probe`):** Die Werkzeuge der vier Welten führen beim Auflösen teils
    Code aus dem Projekt aus (`Gemfile`, Plugins, Bauskripte). Sie arbeiten deshalb an einer Kopie und
    laufen über `sandbox::command`, mit eigenen Ordnern für Zwischenspeicher und Einstellungen. Zurück
    ins Projekt kommen nur Sperrdateien, die es dort schon gab. Installiert wird nichts.
  - **Die Prüfung entscheidet, nicht das Werkzeug:** uv, Poetry ab 2.4, Bundler ab 4 und Yarn ab 4.10
    kennen eine eigene Wartefrist und bekommen sie mit. Composer bekommt für zu junge Versionen eine
    reife genannt, bei Yarn 1 steht sie für einen Moment im Manifest der Kopie. In allen Fällen urteilt danach
    `Inspector` wie bisher, und was nicht besteht, kommt zurück.
  - **`requirements*.txt`:** Dateien aus `uv pip compile` und `pip-compile` entstehen neu aus ihrer
    Quelle, mit den Angaben aus ihrem Kopf. In von Hand gepflegten steigen genaue Angaben
    (`name==1.2.3`) innerhalb der Hauptversion. uv oder pip prüft, ob alles zusammenpasst.
  - **Quellpakete:** uv und pip bauen nichts, außer es ist ein Paket, das schon im Projekt steht und
    das es nur als Quelltext gibt. Das Bauen bleibt in der Abschottung.
  - **Ein Teil hält die anderen nicht auf:** Fehlt ein Werkzeug oder scheitert ein Teilprojekt, kommen
    die übrigen trotzdem dran. Was ausgelassen wurde, steht im Ergebnis und im Vorschlag.
  - **Erst holen, dann prüfen (`autopilot::Latest`):** Der Autopilot holt `origin` ohne Rückfragen und
    mit Zeitgrenze. Fehlt dem Arbeitsordner etwas von `origin/<Basis>`, prüft er Pakete und Anleitungen
    in einer eigenen Arbeitskopie davon. Der Arbeitsordner bleibt unberührt. Ohne Netz gilt der
    vorhandene Stand, und ein Hinweis im Verlauf sagt das.
  - **Feste Fassungen in erzeugten Workflows:** Aktionen stehen mit ihrer Prüfsumme da, Werkzeuge mit
    ihrer Versionsnummer, das Abbild für GitLab mit beidem. Sie werden mit DEVwerft angehoben, auch
    dabei gilt die Wartefrist. Dependabot hält die Aktionen im Projekt aktuell.
  - **Anleitungen abgleichen (`care::guide`):** `AGENTS.md`, `CLAUDE.md` und `GEMINI.md` in allen
    Ordnern. Geprüft werden Skripte (npm, pnpm, Yarn, Bun, Composer), Ziele (Make, Just, Task), Pakete
    und Tests von Cargo, gestartete Dateien, Pfade und Links. Gemeldet wird nur, was sicher fehlt.
    Der Autopilot nennt es einmal als Warnung und ändert nichts.
- **Verworfen:**
  - *Versionen selbst in die Sperrdatei schreiben:* Prüfsummen und abhängige Pakete stimmten dann nicht.
  - *Renovate oder Dependabot lokal starten:* sehr groß, braucht je Welt trotzdem die Werkzeuge und
    kennt die Ausnahme für Sicherheitskorrekturen nicht wie ADR-0052.
  - *Den Arbeitsordner vor der Prüfung aktualisieren:* Er gehört dem Menschen.
  - *Den Agenten die Anleitung prüfen lassen:* kostet je Lauf Geld und rät, wo ein Vergleich genügt.
- **Grenzen:**
  - Das Werkzeug der Paketwelt muss installiert sein. Pipenv, PDM und Pixi fehlen noch.
  - `requirements.txt` mit Prüfsummen, aber ohne erkennbare Quelle bleibt, wie sie ist. Eine aus
    `uv.lock` exportierte Datei wird nicht mit erneuert.
  - Eingecheckte Pakete (`vendor`, `.yarn/cache`) ändern sich nicht mit.
  - Private Verzeichnisse brauchen Zugangsdaten, die in der Abschottung fehlen. Solche Teile werden
    ausgelassen.
  - Ältere Werkzeuge ohne eigene Wartefrist holen Pakete einzeln. Zieht eines etwas zu Junges nach,
    wartet es als Ganzes. Dann dauert es bei großen Projekten auch länger.
  - Der Abgleich der Anleitungen versteht keine Sätze: „`npm run alt` gibt es nicht mehr“ meldet er auch.
    Erfundene Schalter und Befehle fremder Programme erkennt er nicht.
