# ADR-0056: Jede Änderung unter Windows und macOS prüfen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0038 und ADR-0050
- **Kontext:** Die CI prüfte nur unter Linux, unter Windows allein das Anhalten. Fehler auf den
  Systemen, die die meisten Nutzer haben, fielen erst nach einem Release auf. Anhalten, Pfade,
  Abschottung, Zeilenenden und Schlüsselbund verhalten sich dort aber anders.
- **Entscheidung:**
  - Der Job `native` in `ci.yml` lässt Clippy und alle Rust-Tests bei jedem Pull Request auch unter
    `windows-latest` und `macos-15-intel` laufen. Beide sind für öffentliche Repositories kostenlos.
    Größere Runner kosten immer Geld und werden nicht benutzt.
  - **Startversuch auf allen drei Systemen:** `src-tauri/tests/start.rs` startet die App mit
    eingebetteter Oberfläche. Bestanden ist er erst, wenn das Fenster sichtbar ist und die Oberfläche
    ihren ersten Befehl an Rust geschickt hat. Ein Prozess, der nur läuft, genügt nicht. Das
    Erkennen steckt in `start_check.rs`.
  - **Schlüsselbund:** Speichern, Lesen und Löschen laufen gegen den echten Schlüsselbund von
    Windows und macOS. Unter Linux fehlt in der CI ein solcher Dienst.
  - **Zeilenenden** sind überall LF (`.gitattributes`), weil Texte aus dem Repository per
    `include_str!` in der App landen.
  - **Kurze Laufzeit:** Zwischenspeicher schreibt nur `main`; Pull Requests lesen ihn. Sonst
    verdrängen viele kleine Stände den gemeinsamen (Grenze 10 GB). Builds der CI enthalten keine
    Debug-Informationen.
- **Folgen und Grenzen:**
  - Gleich die ersten Läufe fanden echte Fehler: Das abgeschaltete Hook-Verzeichnis (`/dev/null`,
    ADR-0045) war unter Windows ein Ordner im Projekt, und unter macOS überlebte der Helfer einer
    angehaltenen Git-Übertragung (ADR-0050).
  - GitHub lässt im kostenlosen Tarif höchstens fünf macOS-Jobs gleichzeitig laufen. Bei vielen
    offenen Pull Requests warten sie.
  - Auf `macos-latest` (Apple-Chip) fand GitHub in zwei Versuchen innerhalb von 15 Minuten keinen
    freien Rechner und brach ab. Deshalb prüft die CI auf einem Intel-Mac, der meist sofort
    bereitsteht. Fehlt auch der, gilt der Job als abgebrochen („not acquired by Runner“). Das ist
    kein Fehler im Code: `rerun.yml` startet den Lauf einmal neu (ADR-0106).
    Der Code unterscheidet nicht nach Prozessor; für Apple-Chips baut der Release-Workflow. Endet
    das Angebot an Intel-Runnern, muss der Job umziehen.
  - Tests, deren Attrappen Shell-Skripte sind, laufen weiter nur unter Linux und macOS
    (`#[cfg(unix)]`).
  - Signaturen prüft weiter nur der Release-Workflow, Pakete seit ADR-0106 auch die CI.
  - Der Startversuch bedient die App nicht. Durchläufe durch die Oberfläche: ADR-0085 und ADR-0106.
