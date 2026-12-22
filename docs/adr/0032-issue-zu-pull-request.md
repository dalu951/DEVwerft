# ADR-0032: Issue direkt zu Pull Request im geführten Feature-Ablauf

- **Status:** angenommen (2026-12-22)
- **Kontext:** ADR-0024 schuf den persistenten Verlauf für den geführten Feature-Ablauf und
  benannte D6 (Issue → Pull Request) als nächsten Schritt. Nutzer sollen ein offenes Issue
  direkt aus der Repo-Pflege (Triage) oder im Feature-Ablauf auswählen können, ohne den
  Text manuell zu kopieren.
- **Entscheidung:**
  - Neues Datenmodell `LinkedIssue` (`number`, `title`, `url`, `labels`) im Modul
    `devwerft_core::flow`, optional als `#[serde(default)] pub issue` an `FlowRequest`,
    `FlowRecord` und `FlowSummary`. Bestehende Verlaufsdateien bleiben ohne Migration lesbar.
  - Für ein verknüpftes Issue (ohne Roadmap-Aufgabe) erzeugt `issue_branch_name` den Branch
    `issue-<nummer>-<slug>` (reines ASCII, begrenzt auf 40 Zeichen im Slug).
  - Plan-, Test- und Umsetzungsaufträge erhalten die Issue-Metadaten (Nummer, Titel, Labels,
    URL) als Kontextblock.
  - Commit-Trailer und Pull-Request-Beschreibung ergänzen automatisch `Closes #<nummer>`,
    damit verbundene Git-Dienste das Issue beim Merge schließen.
  - `flow_open_issues` lädt offene Issues (ohne Pull Requests) über die bestehende
    `Forge::list_open_issues`-Schnittstelle des verbundenen Kontos.
  - Ein leichtgewichtiger Frontend-Store (`flowIssue.svelte.ts`) übergibt ein Issue aus der
    Triage direkt an `Sitzungen → Feature bauen`.
- **Folgen:** Issues aus GitHub, Gitea/Forgejo, GitLab und Azure DevOps lassen sich in einem
  Klick bis zum Pull Request bearbeiten; die Verknüpfung bleibt im Verlauf sichtbar.
