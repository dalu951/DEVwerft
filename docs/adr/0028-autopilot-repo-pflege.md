# ADR-0028: Autopilot für die Repo-Pflege

- **Status:** angenommen (2026-12-19)
- **Kontext:** Die Repo-Pflege (ADR-0009) lief bisher nur, wenn jemand sie öffnet. „Sorglos“
  heißt aber: DEVwerft schaut selbst regelmäßig nach, meldet sich nur bei Neuem und bereitet
  Routinearbeit als Vorschlag vor. ADR-0009 schloss Hintergrunddienste aus; gemeint war ein
  Dienst außerhalb der App. Der Autopilot läuft ausschließlich in der App des Nutzers.
- **Entscheidung:**
  - **Zeitplan je Projekt** (täglich oder wöchentlich zu einer vollen Stunde, Ortszeit), abgelegt
    in `autopilot.json` im Konfigordner der App. Die App prüft jede Minute, was fällig ist;
    verpasste Termine werden nachgeholt, Termine vor dem Einschalten nicht.
  - **Prüfungen:** Branches, Abhängigkeiten, Sicherheit (OSV + lokale Geheimnissuche) und,
    wenn ein Konto zum Remote passt, Issues und PRs. Fehler eines Bereichs werden zum Befund,
    der Rest läuft weiter. Je Projekt bleiben die letzten zehn Läufe im Verlauf.
  - **Benachrichtigungen nur bei Neuem:** Jeder Befund hat einen stabilen Schlüssel. Gemeldet
    werden neue Warnungen und kritische Befunde sowie neue Vorschläge; reine Hinweise
    (veraltete Pakete, alte Branches) landen still im Verlauf.
  - **Vorschlags-PRs statt Änderungen:** Kompatible Abhängigkeits-Updates entstehen in einem
    eigenen `git worktree` auf Basis von `origin/<Basis>`, damit der Arbeitsordner (auch mit
    ungesicherten Änderungen) nie angefasst wird. Der Branch `pflege/abhaengigkeiten-…` wird
    übertragen, als PR eröffnet und lokal wieder gelöscht. Ist schon ein solcher PR offen,
    entsteht kein zweiter. Zusammenführen bleibt Sache des Menschen, außer er
    erlaubt es je Projekt (ADR-0124). Wird die CI rot, zerlegt er den Vorschlag (ADR-0156).
    Neue Versionen bereitet er vor, veröffentlicht sie aber nie (ADR-0160).
  - **Tray-Betrieb:** Symbol im Infobereich (öffnen, alle prüfen, anhalten, beenden). Schließen
    des Fensters versteckt es nur, solange ein Autopilot an ist und „im Infobereich
    weiterlaufen“ gilt. Optionaler Autostart startet versteckt (`--hidden`). Ein zweiter Start
    holt das laufende Fenster nach vorn (Single-Instance), damit es auch ohne sichtbares
    Tray-Symbol (z. B. GNOME ohne AppIndicator-Erweiterung) erreichbar bleibt.
- **Folgen:** Neue Plugins `notification`, `autostart`, `single-instance` und Tauri-Feature
  `tray-icon`. Alle werden nur aus Rust benutzt, die Capabilities der Oberfläche bleiben
  unverändert. Unter Linux braucht das Tray-Symbol `libayatana-appindicator3`. Seit
  ADR-0084 holt der Autopilot vor der Prüfung den neuesten Stand von `origin`.
