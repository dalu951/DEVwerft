# ADR-0051: Projekte vor dem ersten Agentenstart freigeben

- **Status:** angenommen (2026-12-23), ergänzt ADR-0043, ADR-0046 und ADR-0048
- **Kontext:** Ein Repository kann Dateien mitbringen, die Agenten von selbst laden oder ausführen:
  Hooks, MCP-Server, Plugins, Skills. Der Wurm
  [ChainDrop](https://www.microsoft.com/en-us/security/blog/2026/08/04/chaindrop-supply-chain-compromise-anatomy-self-propagating-worm/)
  schrieb `.claude/settings.json` und `.vscode/tasks.json` in Repositorys, um beim nächsten Öffnen
  wieder zu laufen. Die Agenten fragen im Hintergrundbetrieb nicht selbst nach, Gemini CLI startet
  die App sogar mit `--skip-trust`. Plugins und MCP-Server für OpenCode halten sich außerdem nicht
  an „Nur lesen“ und „Vorsichtig“ (ADR-0048). Unter Windows hält sie bisher auch keine Abschottung.
- **Entscheidung:**
  - **Eine Stelle für alle Starts.** `SessionProcess::start_command` prüft zuerst
    `trust::check`, noch vor der Versionsabfrage von OpenCode, die schon Plugins lädt. Ein neuer
    Startweg kann die Prüfung nicht vergessen. `ensure_ready` prüft zusätzlich, bevor
    Einrichtung und Geheimnisse der MCP-Server ins Spiel kommen.
  - **Was zählt** (`trust/scan.rs`): die Ordner und Dateien aller sechs Agenten im ganzen
    Repository, `.vscode/tasks.json` und Skripte im Projekt, die eine Einstellung aufruft. Verweise
    werden bis zum Inhalt verfolgt.
  - **Was nicht zählt:** reine Anleitungen wie `AGENTS.md`, `CLAUDE.md` und `rules/*.md`, sonst
    fragte die App nach jeder gelernten Regel. Ebenso Laufzeitdaten der Agenten und
    Bauergebnisse, die Git ausschließt. Ein Pull bringt sie nicht mit.
  - **Fingerabdruck je Datei** (SHA-256) in `trust.json` im Konfigordner der App, den Agenten in
    der Abschottung nicht sehen. Je Datei bleiben 20 Fassungen freigegeben, damit ein
    Branchwechsel nicht jedes Mal nachfragt. Arbeitskopien gehören zum Haupt-Repository.
  - **Freigegeben wird nur, was zu sehen war.** Die Oberfläche schickt die gezeigten
    Fingerabdrücke zurück. Hat sich eine Datei inzwischen geändert, bleibt sie offen. Zu
    geänderten Dateien zeigt sie den Unterschied zur letzten Freigabe, wenn Git sie noch kennt.
  - **Wer ändert, ist egal.** Auch was ein Agent selbst in diese Dateien schreibt, muss der Mensch
    sehen, denn er könnte dazu verleitet worden sein. Ausnahme: Was der Mensch über die App
    veranlasst (MCP-Server, Skills, Einrichtung), gilt durch `trust::keep` als gesehen.
  - **Von Hand: nachfragen. Von selbst: warten.** Vor einem Start fragt ein Dialog. Arbeit im
    Hintergrund hält an, die Übersicht des Projekts und „Mein Produkt“ zeigen, warum.
    Eine Roadmap-Aufgabe gilt dadurch nicht als gescheitert.
  - **Der Prüfer aus dem ECC-Paket läuft nicht mit.** Er müsste bei jedem Start über npm geladen
    werden, und ein „nichts gefunden“ würde die Entscheidung des Menschen nur scheinbar ersetzen.
- **Folgen und Grenzen:**
  - Bestehende Projekte mit solchen Dateien fragen nach dem Update einmal nach, auch Spiele aus der
    Vorlage. Projekte ohne sie merken nichts.
  - Was ein freigegebenes Skript selbst nachlädt, sieht die Prüfung nicht, ebenso wenig Umwege wie
    `npm run …` oder Pakete, die ein MCP-Server mit `npx` aus dem Netz holt.
  - Sichtbare Anweisungen in `AGENTS.md` & Co. bleiben möglich. Dagegen helfen Abschottung und Review.
  - Laufende Agenten hält eine Änderung nicht an. Erst der nächste Schritt prüft wieder.
  - Eingebautes Terminal, Editoren und Agenten, die der Mensch außerhalb der App startet, sind nicht
    betroffen. `.vscode/tasks.json` zeigt die App, verhindern kann sie den Start in VS Code nicht.
  - Einstellungen im Benutzerordner gehören dem Nutzer und werden nicht geprüft.
