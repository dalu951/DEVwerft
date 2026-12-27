# ADR-0105: Alte Daten überstehen jedes Update, beschädigte Dateien sperren nichts

- **Status:** angenommen (2026-12-24), ergänzt ADR-0020, ADR-0056 und ADR-0085
- **Kontext:** Zwischen 0.1.1 und der nächsten Fassung liegen über fünfzig größere Änderungen. Ob die neue
  App mit den Daten der alten zurechtkommt, hatte niemand geprüft, auch nicht, ob die alte sich unter
  Windows wirklich selbst aktualisiert. Dazu sperrte eine einzige unlesbare Datei ihren ganzen Bereich:
  Die App zeigte dort bei jedem Aufruf denselben Fehler, und einen Weg heraus gab es nur von Hand.
- **Optionen für alte Daten:** Dateien von Hand nachbauen (beweist nur, was man sich dachte) · alten
  Quellcode in der CI bauen (langsam, und nicht das, was Nutzer haben) · die veröffentlichte App ihre
  Daten selbst schreiben lassen und den Ordner ablegen
- **Optionen für beschädigte Dateien:** weiter sperren · still neu anfangen (Daten wären beim nächsten
  Speichern weg) · beiseitelegen, neu anfangen und es sagen
- **Entscheidung:**
  - **Vorlage aus der echten Fassung:** `e2e/altdaten/fuellen.mjs` bedient die veröffentlichte App über
    ihre eigenen Befehle: Projekte, ein fertiges und ein halbfertiges Produkt, Verlauf, Budget, Modelle,
    Sicherung, Kopplung und mehr. Der Ordner liegt danach unter `e2e/altdaten/<Fassung>`, was Text ist
    offen, der Rest als Archiv. Er stammt von keinem echten Nutzer.
  - **Bei jedem Pull Request** öffnet die gebaute App jede Vorlage, unter Linux ganz (alle Bereiche, und das
    halbfertige Produkt baut bis zum Ende weiter), unter Windows Einstellungen und Aufzeichnungen. Der Kern
    liest die Vorlagen auf allen drei Systemen (`tests/old_data.rs`).
  - **Das echte Update** läuft im Release-Workflow, bevor jemand das Release sieht: Die unveränderte alte
    App sucht, lädt, prüft die Signatur, spielt ein und startet neu. Statt GitHub antwortet ihr
    `e2e/update-kanal.mjs` über `HTTPS_PROXY`, mit einem Zertifikat, dem nur dieser Rechner glaubt. Der
    echte Update-Kanal bleibt unberührt. Pull Requests am Workflow prüfen das unter Linux.
  - **Jede Fassung legt ihren Ordner dazu.** `scripts/old-data.test.mjs` schlägt sonst fehl.
  - **Beschädigte Zustandsdateien** liest die App nur über `damaged::read`: Der Inhalt kommt einmal nach
    `beschaedigt/` neben der Datei, der Bereich beginnt leer, und oben in der App steht, was betroffen ist
    und wo der alte Inhalt liegt. Klappt das Beiseitelegen nicht, bleibt es beim Fehler, denn sonst
    überschriebe das nächste Speichern das Einzige, was noch da ist.
  - **Wo Grenzen standen, startet erst einmal nichts:** Waren `budget.json`, `models.json` oder
    `sandbox.json` beschädigt, hält `history::meter` jeden Agenten an, bis der Nutzer den Hinweis
    bestätigt. Sonst liefe er ohne Budget oder mit anderem Schutz als eingestellt.
  - **Herkunftsnachweise nur noch von `main` und Tags:** Ein Probelauf von einem anderen Branch schriebe
    sonst einen unfertigen Stand dauerhaft in ein öffentliches Verzeichnis (ergänzt ADR-0092).
  - **Das AppImage behält seine Umgebung für sich.** Das echte Update zeigte unter Ubuntu 26.04 einen Fehler:
    Die alte App spielte es ein, startete aber nicht neu. Sie vererbt ihre eigenen Bibliotheken über
    `LD_LIBRARY_PATH`, und daran scheitert dort schon `/usr/bin/env`, mit dem das neue AppImage beginnt. Weil
    0.1.1 sich nicht mehr ändern lässt, macht `scripts/appimage-start.sh` das neue Paket dagegen fest. Aus
    demselben Grund bekommen Programme des Nutzers (Agenten, Terminal, Git) über `process::command` jetzt
    dessen Umgebung: Sonst startete dort kein Agent aus npm und auf keinem System ein Python.
    Ein Produkt, das 0.1.1 dort deshalb angehalten hat, wartet nach dem Update noch auf „Weitermachen“.
    Links und Dateien öffnet deshalb `devwerft_core::browse` statt des Opener-Plugins von Tauri: Das gab
    dem Browser die Bibliotheken des AppImage mit. Angeklickte Links der Oberfläche scheiterten dort sogar auf
    jedem System still an der fehlenden Freigabe, sie gehen jetzt über `WebLinks.svelte` denselben Weg.
- **Grenzen:**
  - macOS: Ohne Treiber für die Webansicht klickt dort niemand auf „Installieren“.
    `scripts/macos-update-check.sh` tauscht die App aus wie der Updater und startet sie mit den alten Daten.
  - Windows und macOS prüfen das Update nur bei einem Tag oder einem Lauf von Hand, ohne die Projektordner
    der Vorlage: Deren Pfade gelten nur unter Linux.
  - In den Durchläufen gibt es keinen Schlüsselbund. Dass Zugangsdaten und Kopplung erhalten bleiben, stützt
    sich darauf, dass ihr Name im Schlüsselbund seit 0.1.1 gleich ist.
  - Geprüft wird das AppImage und das Installationsprogramm (`-setup.exe`), nicht `.deb`, `.rpm` und `.msi`.
  - Nicht beiseitegelegt werden einzelne Einträge in Verlauf und Vergleichen (sie werden wie bisher
    übersprungen), die Roadmap im Projekt (sie gehört dem Nutzer und meldet weiter ihren Fehler) und die
    Einstellungen von ECC.
- **Folgen:** Neue Zustandsdateien lesen mit `damaged::read` und bekommen einen Namen in `src/lib/damaged.ts`,
  `scripts/damaged-areas.test.mjs` prüft das.
