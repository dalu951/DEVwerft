# ADR-0106: Kernwege und fertige Pakete unter Windows und macOS prüfen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0056 und ADR-0085
- **Kontext:** Die Wege durch die fertige App liefen nur unter Linux (ADR-0085), die meisten Nutzer haben
  aber Windows. Dort prüfte die CI Rust-Tests und einen Start. Ob sich das Installationsprogramm
  installieren und wieder entfernen lässt und ob die App aus dem Abbild für macOS startet, hatte nur ein
  Mensch von Hand gesehen. Dazu machten Mac-Läufe `main` rot, wenn GitHub keinen Rechner frei hatte.
- **Entscheidung:**
  - **Dieselben Durchläufe unter Windows,** bei jedem Pull Request, mit derselben Datei
    `e2e/kernwege.test.mjs`. Verschieden sind nur Start und Umgebung: `msedgedriver` statt
    `WebKitWebDriver`, und der Heimordner kommt über `USERPROFILE`, aus dem Windows die Ordner für
    Einstellungen und Daten ableitet. Die Attrappen liegen dort als `.cmd` wie von npm angelegt, die
    Auflösung aus ADR-0061 läuft also mit.
  - **Der Treiber passt zur Webansicht:** `scripts/edge-driver.ps1` holt von Microsoft genau die Fassung
    der installierten WebView2-Laufzeit und prüft die Unterschrift. Der vorinstallierte Treiber gehört zu
    Edge, und beide sind oft eine Hauptversion auseinander.
  - **Nacheinander statt zu dritt:** Unter Windows holt ein zweiter Start das laufende Fenster nach vorn.
    Das ist gewollt und bleibt auch für Durchläufe so.
  - **Installationsprogramm:** `npm run e2e:installation` installiert ein Paket ohne Rückfragen, sieht unter
    „Installierte Apps“ nach, öffnet die App daraus, bedient sie und entfernt sie wieder. Einstellungen des
    Nutzers müssen das überstehen. Bei jedem Pull Request mit dem Paket der Debug-Fassung, im
    Release-Workflow mit den fertigen Paketen (`-setup.exe` und `.msi`), bevor sie ins Release kommen.
  - **Abbild für macOS:** `scripts/dmg-check.sh` öffnet es, zieht die App heraus, prüft Version, Prozessoren
    und Unterschrift und startet sie, bis sich ihre Oberfläche meldet. Ebenfalls an beiden Stellen. Dafür
    gilt `DEVWERFT_START_CHECK` jetzt auch in fertigen Fassungen. Die Variable beendet nur die App, und wer
    sie setzen kann, kann das ohnehin.
  - **Fehlende Rechner:** Wird ein Lauf nur rot, weil GitHub keinen Rechner frei hatte, startet
    `rerun.yml` ihn einmal neu. Erkannt wird das an GitHubs eigener Meldung. Scheiterte daneben etwas
    anderes, bleibt der Lauf rot, und ein zweites Mal startet er nicht.
  - **Als Administrator,** wie auf GitHub-Rechnern, überhört WebView2 die Umgebungsvariable, über die der
    Treiber den Anschluss zum Steuern öffnet. Dort setzt `edge-driver.ps1` dieselbe Angabe als Richtlinie
    für `devwerft.exe`. Auf einem gewöhnlichen Rechner tut das Skript das nicht und verlangt eine Konsole
    ohne diese Rechte.
- **Was dabei auffiel und behoben ist:**
  - Neue Eingabefelder bekamen unter Windows keinen Fokus: Das Attribut `autofocus` wirkt dort nur, solange
    nichts anderes den Fokus hat. Jetzt tut es `use:takeFocus`, `scripts/dialog-guard.test.mjs` prüft das.
  - Eine abgelehnte Änderung blieb unter „Prüfen“ und „Git“ als geändert stehen. Git schreibt unter Windows
    CRLF, und libgit2 hält eine Datei mit anderer Länge für geändert. Solche Fälle entscheidet jetzt `git`.
- **Verworfen:**
  - *`tauri-driver`:* reicht auch unter Windows nur weiter und müsste in jedem Lauf gebaut werden.
  - *Eigene Kennung der App je Durchlauf,* um mehrere gleichzeitig zu starten: Dann liefe nicht mehr das
    Programm, das Nutzer bekommen.
- **Grenzen:**
  - macOS: Für die Webansicht dort gibt es keinen Treiber. Es bleibt beim Start.
  - GitHub-Rechner haben Administratorrechte und WebView2. Ein Windows-Konto ohne diese Rechte, ein Rechner
    ohne WebView2 und die Warnung von SmartScreen bleiben Handproben.
  - Der Release-Workflow baut Windows und macOS nur bei einem Tag oder von Hand, nicht bei Pull Requests.
  - `rerun.yml` wirkt erst, wenn es auf `main` liegt, und nur für „CI“ und „Mobile“. Ein Release startet
    weiterhin ein Mensch neu.
