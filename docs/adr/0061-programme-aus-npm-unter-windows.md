# ADR-0061: Programme aus npm unter Windows ohne `cmd.exe` starten

- **Status:** angenommen (2026-12-23), ergänzt ADR-0002 und ADR-0017
- **Kontext:** npm legt unter Windows für jeden Befehl eine `.cmd`-Datei an. Auf einem echten Rechner
  fielen damit zwei Fehler auf:
  - Ein mit npm installiertes Claude Code galt als „nicht installiert“, weil Windows ohne Endung nur
    `.exe` findet.
  - Der Start scheiterte mit „batch file arguments are invalid“. `.cmd`-Dateien laufen über `cmd.exe`,
    und Rust lehnt dafür Argumente mit Zeilenumbruch ab. Die Arbeitsweise, die jeder Agent mitbekommt,
    hat immer mehrere Zeilen. Betroffen waren also alle sechs Agenten.

  Die Ablehnung ist richtig: `cmd.exe` liest Argumente als Befehlstext
  ([CVE-2024-24576](https://blog.rust-lang.org/2024/04/09/cve-2024-24576/)), und Aufträge enthalten
  Text von Dritten (ADR-0046).
- **Entscheidung:**
  - **`harness/shim.rs` liest die `.cmd`-Datei** und startet, was darin steht, direkt: `node` mit dem
    Skript oder die `.exe`. Es erkennt die Formate von npm und pnpm. `cmd.exe` ist nicht mehr
    beteiligt, also kann dort auch kein Auftrag etwas auslösen.
  - **Ein Weg für alle Starts:** Erkennung und Einrichtung (`ecc/runner.rs`), Pflege (`care/tool.rs`),
    Prüfungen (`journey/runner.rs`) und Agenten (`harness/process.rs`, `opencode.rs`) nutzen dieselbe
    Auflösung. Die drei festen Listen mit Programmnamen sind entfallen.
  - **Der Schutz von Rust bleibt.** Unbekannte `.cmd`-Dateien, etwa selbst geschriebene, starten wie
    bisher über `cmd.exe`. Mehrzeilige Aufträge lehnt Rust dort weiter ab, die App erklärt es.
  - **Nachweis bei jeder Änderung:** `tests/npm_agents.rs` lässt das echte npm die Dateien schreiben
    und prüft unter Windows, dass jeder Agent seine Argumente unverändert bekommt.
- **Verworfen:**
  - *Argumente selbst für `cmd.exe` zitieren (`raw_arg`):* umginge genau die Schutzprüfung.
  - *Zeilenumbrüche ersetzen:* verändert den Auftrag, etwa bei Code und Protokollen.
  - *Aufträge über stdin:* Die Arbeitsweise und die Einstellungen für Codex blieben trotzdem Argumente,
    und nicht jeder Agent liest stdin gleich.
- **Grenzen:**
  - Windows erlaubt je Aufruf 32.767 Zeichen. Bei längeren Aufträgen nennt die App den Grund.
  - `NODE_PATH` aus pnpm-Dateien wird nicht übernommen.
  - OpenCode 1 setzt den Auftrag auf jedem System selbst in Anführungszeichen und stellt
    Anführungszeichen darin einen Schrägstrich voran.
- **Nachtrag (2026-12-23), kein Konsolenfenster:** Die App hat unter Windows keine Konsole. Deshalb gab
  Windows jedem Agenten, jedem `git` und jedem `npm` ein eigenes Fenster, und wer es schloss, beendete
  das Programm. Alle Starts gehen jetzt über `process::command` mit `CREATE_NO_WINDOW`. Kindprozesse
  erben die unsichtbare Konsole. Das Job-Objekt, das Läufe samt Kindern beendet (ADR-0050), bleibt
  davon unberührt. `tests/no_window.rs` prüft beides: kein Fenster unter Windows, kein direktes
  `Command::new` im Code der App.
