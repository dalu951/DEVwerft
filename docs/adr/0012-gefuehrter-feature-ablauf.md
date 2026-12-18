# ADR-0012: Geführter Feature-Ablauf mit eigener Prüfung

- **Status:** angenommen (2026-12-18)
- **Kontext:** Nutzer sollen nur sagen, was entstehen soll („Feature X“). Devwerft soll die
  ECC-Arbeitsweise (Plan → TDD → Review → Verification-Loop) von selbst durchziehen und nur
  Fortschritt und Ergebnis zeigen. Einem Agenten, der „fertig“ meldet, darf man dabei nicht
  einfach glauben.
- **Entscheidung:**
  - Der Ablauf liegt im Rust-Kern (`devwerft_core::flow`) als feste Folge von sieben Schritten:
    Vorbereiten → Planen → Tests zuerst → Umsetzen → Review → Abschluss-Prüfung → Übergeben.
    Agent, Git, Prüfungen und Übergabe stecken hinter Traits und sind ohne Werkzeuge testbar.
  - Der Agent ist ein Harness (ADR-0002), das über alle Schritte **dieselbe Unterhaltung**
    fortsetzt (`--resume`), damit der Plan im Kontext bleibt. Die ECC-Arbeitsanweisung läuft wie
    bei Sitzungen im Hintergrund mit (ADR-0008). Geplant wird **schreibgeschützt**
    (Standardmodus ohne Rückfragen: Änderungen und Befehle werden abgelehnt).
  - **Devwerft prüft selbst** nach jedem Schritt:
    - Vorbereiten: kein ungespeicherter Stand, eigener Branch `devwerft/<kurztitel>`.
    - Planen: Plan nicht leer, keine Datei geändert.
    - Tests zuerst: Es gibt neuen Testcode (Pfad oder Inhalt), und der Testlauf **scheitert**
      (RED). Sind die Tests schon grün, geht der Agent mit Begründung in eine zweite Runde.
    - Umsetzen: Tests, Lint und Typprüfung laufen bei Devwerft; Fehler gehen mit dem Ende der
      Ausgabe zurück an den Agenten (höchstens drei Runden).
    - Abschluss-Prüfung: alle Prüfungen inklusive Build und der Secret-Scan der Repo-Pflege
      (ADR-0010) über jede geänderte
      Datei (höchstens zwei Runden). Gefundene Werte werden nie an den Agenten zurückgegeben,
      nur Datei, Zeile und Art.
    - Übergeben: Conventional Commit `feat: …`; auf Wunsch Push mit dem System-Git (nutzt die
      vorhandene Anmeldung) und Pull Request über das verbundene Konto, dessen Host zum Remote
      `origin` passt (ADR-0008 Git-Dienste).
  - Prüfungen werden aus den Manifesten erkannt (`care::detect_projects`): Rust
    (`cargo test`, Clippy), Node (`check`/`typecheck`, `lint`, `test`, `build` aus
    `package.json`), Go (`go test`, `go vet`), Python (`pytest`). Fehlt ein Werkzeug, gilt die
    Prüfung als „nicht verfügbar“, nicht als gescheitert.
  - Oberfläche: „Sitzungen“ bekommt die Umschaltung „Feature bauen“ (Standard) und „Freie
    Sitzung“. Der Ablauf zeigt die sieben Schritte, den aktuellen Arbeitsschritt, Runden,
    Prüfergebnisse, den Plan zum Aufklappen und am Ende Branch, Commit und Pull Request.
- **Folgen:** Die Arbeit des Agenten wird überprüfbar, ohne dass Nutzer ECC kennen müssen.
  Projekte ohne erkennbare Prüfungen laufen durch, die Oberfläche sagt aber, dass nichts
  automatisch geprüft werden konnte. Aufgaben aus Roadmaps (ADR-0013) werden als Ziel
  übergeben und bekommen einen `Roadmap-Task:`-Hinweis im Commit, sobald die Schnittstelle in
  `main` ist.
