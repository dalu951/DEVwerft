# ADR-0034: Git-Dienste mit PR-Aktionen, Issues und Klonen

- **Status:** angenommen
- **Datum:** 2026-12-22

## Kontext

In der Ansicht „Dienste“ (`ForgeView`) konnten bisher nur Konten verbunden,
Repositories gelistet sowie offene Pull Requests angezeigt und erstellt werden.
Für den vollständigen Alltag ohne Browser-Wechsel fehlten:

1. Detailansicht eines Pull Requests mit Beschreibung, Kommentaren und Merge-Status,
2. Kommentieren und Mergen (Merge / Squash / Rebase) direkt in der App,
3. Anzeigen und Anlegen von Issues (soweit der Dienst Issues anbietet),
4. Klonen eines Repositories in einen gewählten lokalen Ordner, optional mit
   direkter Aufnahme in die Projektliste.

## Entscheidung

- **Gemeinsame Schnittstelle (`Forge`):** Das bestehende Trait wird um
  `get_pull_request_detail`, `merge_pull_request` und `create_issue` ergänzt
  (Standard-Rückgabe `ForgeError::Unsupported`). Bereits vorhandene Methoden
  (`comment_on_pull_request`, `list_open_issues`) werden wiederverwendet.
- **Dienst-Eigenheiten:**
  - GitHub und Gitea/Forgejo unterstützen alle Aktionen; Gitea nutzt beim Merge
    `POST .../merge` mit dem Feld `Do`.
  - GitLab nutzt Merge Requests (`/merge_requests/{iid}`), Notizen und Issues.
  - Bitbucket Cloud und Bitbucket Data Center unterstützen PR-Details,
    Kommentare und Merges; für `create_issue` geben beide `Unsupported` zurück,
    da Issues dort in Jira liegen.
  - Azure DevOps bildet Issues auf Work Items (`$Issue`) per JSON-Patch und
    Merges auf `status: "completed"` ab.
- **Sicheres Klonen (`git::clone_repo`):** Läuft über das installierte `git`
  ohne Shell (`git clone -- <url> <ziel>`). Es werden nur `https://`,
  lokales `http://localhost`/`127.0.0.1`/`[::1]`, `ssh://` und `git@...`
  akzeptiert; `ext::`, `fd::` und Adressen mit führendem `-` werden abgelehnt.
  Bei HTTPS-Klonen mit Konto-Token wird der bestehende temporäre
  Credential-Helper (`care::publish::HELPER`) über Umgebungsvariablen genutzt;
  das Token steht nie in der URL oder in Prozessargumenten. Der Zielordner darf
  noch nicht existieren oder muss leer sein.

## Konsequenzen

- Keine neuen Laufzeitabhängigkeiten; vollständige Abdeckung über Mock-HTTP-Tests.
- Das Token bleibt ausschließlich im Schlüsselbund des Betriebssystems.
- Die Nutzeroberfläche unterscheidet Pull Requests und Merge Requests weiterhin
  dienstspezifisch (`kindForm`).
