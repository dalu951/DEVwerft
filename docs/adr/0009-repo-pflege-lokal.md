# ADR-0009: Repo-Pflege lokal, CI des Nutzers optional

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft soll Repositories „sorglos“ pflegen: Branches aufräumen, Abhängigkeiten
  aktualisieren, Sicherheits-Scans, Releases mit Changelog, Issues und PRs sortieren. Alle Daten
  bleiben beim Nutzer, das Projekt betreibt keine Server.
- **Entscheidung:**
  - Jede Pflegeaufgabe läuft **lokal** im Rust-Kern (git2 bzw. die Werkzeuge des Ökosystems wie
    `cargo` oder `npm`) und zeigt vor jeder Änderung, was passieren wird.
  - Wer es dauerhaft automatisch will, bekommt eine **Konfiguration für die eigene CI**
    (z. B. Dependabot/Renovate, Workflows für GitHub Actions, Gitea/Forgejo Actions, GitLab CI),
    die Devwerft ins Repository schreibt. Devwerft selbst läuft dort nicht.
  - Destruktive Schritte sind **umkehrbar** oder brauchen eine ausdrückliche Auswahl:
    Branches werden erst nach Prüfung aller Kandidaten gelöscht (alles oder nichts), ihr letzter
    Commit wird gemerkt und lässt sich mit „Rückgängig“ wiederherstellen. Branches mit Commits,
    die im Basis-Branch fehlen, sind nie vorausgewählt.
- **Folgen:** Keine Hintergrunddienste und keine Konten bei Drittanbietern nötig. Squash-Merges
  erkennt Devwerft lokal nur über den gelöschten Upstream („auf dem Server gelöscht“).
