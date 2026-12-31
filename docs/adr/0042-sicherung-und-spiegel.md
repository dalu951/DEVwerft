# ADR-0042: Sicherung und Spiegel

- **Status:** angenommen (2026-12-23), ergänzt durch ADR-0132 und ADR-0142
- **Kontext:** Wer mit DEVwerft baut, hat sein Projekt oft nur auf einem Rechner und noch
  keinen Git-Dienst. Ein gelöschter Ordner, ein umgeschriebener Verlauf oder ein Defekt
  kostet dann alles. Git allein schützt nicht, was noch nicht committet ist.
- **Entscheidung:**
  - **Stände in einem Bare-Repository je Projekt (`devwerft_core::backup`):** Ein Stand hält
    Branches und Tags unter `refs/devwerft/<zeit>/` fest, dazu einen Commit mit allen Dateien
    des Arbeitsordners. Gleiche Inhalte belegen nur einmal Platz. Weil jeder Stand eigene
    Verweise hat, überlebt auch, was im Projekt gelöscht oder umgeschrieben wird. Das Projekt
    selbst wird nur gelesen. Ein `git clone --mirror` hätte solche Fehler mitkopiert.
  - **Von Anfang an eingeschaltet, täglich oder stündlich:** Es bleibt auf dem Rechner und
    ändert nichts am Projekt. Deshalb läuft es auch bei angehaltenem Autopiloten. Ohne
    Änderung entsteht kein neuer Stand. Behalten werden die neuesten 10 und je einer für 14
    Tage, 8 Wochen und 12 Monate.
  - **Ordner wählbar:** Standard ist der Datenordner der App. Die Oberfläche sagt, dass das
    nicht gegen einen Defekt hilft. Fehlt ein gewählter Ordner (Laufwerk abgezogen), meldet
    DEVwerft das und legt ihn nicht neu an.
  - **Wiederherstellen überschreibt nie:** Es entsteht immer ein neuer Ordner, der erst am
    Ende seinen Namen bekommt. Auch Projekte, die es nicht mehr gibt, lassen sich zurückholen.
  - **Spiegel nur auf Wunsch:** Je Projekt beliebig viele Ziele bei verbundenen Konten. Neue
    Repositories legt DEVwerft privat an (GitHub, Gitea/Forgejo, GitLab), sonst wählt der
    Nutzer ein leeres. Ein öffentliches Ziel braucht eine eigene Bestätigung.
  - **Ein Spiegel überschreibt nur Eigenes:** DEVwerft merkt sich, was es übertragen hat, und
    pusht mit `--force-with-lease` auf genau den gelesenen Stand. Hat jemand im Ziel etwas
    geändert, bleibt es stehen und wird gemeldet. Gelöscht wird im Ziel nichts.
  - **Zugangsdaten:** Vor dem Spiegeln werden die Dateien aller zu übertragenden Stände
    durchsucht. Bei einem Fund wird nichts übertragen. Seit ADR-0142 gilt das auch
    für alle Commits, die zum ersten Mal ins Ziel kämen. Das Token geht nur an den Server des
    Kontos, Weiterleitungen folgt der Push nicht.
  - **App-Daten:** Eine JSON-Datei aus einer festen Liste von Dateien, täglich im
    Sicherungsordner und von Hand exportierbar. Tokens, MCP-Schlüsselnamen, Handy-Kopplung und
    Spiegel sind nie dabei, der Verlauf nur auf Wunsch. Beim Einspielen behalten vorhandene
    Konten und Modelle ihre Adresse, damit eine fremde Datei kein Token umlenken kann.
  - **Abschottung (ADR-0043):** `sandbox.json` zieht nicht mit um, damit eine fremde Datei den
    Schutz der Agenten nicht lockern kann. An den Sicherungsordner kommen Agenten nicht heran.
- **Grenzen:**
  - Dateien aus der Ignorierliste (etwa `.env`), Stashes, eigene Repositories innerhalb des
    Projekts und lose Dateien über 100 MB sind nicht enthalten. Die beiden letzten werden
    beim Stand genannt.
  - Von Git LFS sichert ein Stand den Inhalt der Dateien im Arbeitsordner (bis 100 MB). Ältere
    Fassungen und Spiegel enthalten nur die Verweise.
  - Verschlüsselt ist die Sicherung nur mit Passwort (ADR-0132).
  - Gesichert wird nur, solange DEVwerft läuft. Verpasstes wird beim nächsten Start nachgeholt.
- **Folgen:** Zustand und Spiegel stehen in `backup.json` im Konfigordner. Die Stände sind
  normales Git und lassen sich auch ohne DEVwerft auslesen:
  `git fetch <sicherung> 'refs/devwerft/<zeit>/heads/*:refs/heads/*'`.
