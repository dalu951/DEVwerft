# ADR-0016: Projekt-Zentrale mit Projektliste und Startseite je Projekt

- **Status:** angenommen (2026-12-18)
- **Kontext:** Bisher merkte sich jeder Bereich seinen Ordner selbst (`devwerft.lastRepo` für Git,
  Roadmap und Repo-Pflege, `devwerft.workdir` für Sitzungen) im `localStorage` der Oberfläche.
  Wer mehrere Projekte betreut, musste in jedem Bereich neu wählen, und es gab keinen Ort, der den
  Stand eines Projekts auf einen Blick zeigt. Spätere Pakete (Autopilot der Repo-Pflege, parallele
  Agenten, CI-Wächter) brauchen einen gemeinsamen Projektbegriff.
- **Entscheidung:**
  - **Projektliste im Rust-Kern** (`devwerft_core::project::ProjectRegistry`), gespeichert als
    `projects.json` im Konfigurationsordner der App. Ein Eintrag hat eine stabile Kennung, einen
    Namen und den Pfad. Pfade werden kanonisiert, damit ein Ordner nur einmal vorkommt. Entfernen
    nimmt ein Projekt nur aus der Liste, der Ordner bleibt unberührt. Die Projektart kommt weiter
    aus `.devwerft/project.json` im Projekt (ADR-0011) und wird nicht doppelt gespeichert.
  - **Ein gewähltes Projekt für alle Bereiche:** Die Seitenleiste zeigt oben einen Projektwechsler.
    Sitzungen, Roadmap, Git und Repo-Pflege bekommen den Ordner als Eigenschaft und haben keine
    eigene Ordnerauswahl mehr. Beim Wechsel startet jeder Bereich frisch. Die alten
    `localStorage`-Ordner werden beim ersten Start einmalig in die Liste übernommen.
  - **Startseite „Übersicht“ je Projekt** in zwei Teilen, damit sie sofort steht:
    `project_overview` (lokal, ohne Netz: Git-Stand, Roadmap-Fortschritt mit nächstem Ziel und
    nächsten Aufgaben, Pflege-Hinweise aus Git, Releases und der Selbstkontrolle der Roadmap) und
    `project_remote` (Git-Dienst: offene Pull Requests und CI-Status des letzten Commits). Fehlt
    ein Konto, liefert `project_remote` einen Hinweis statt eines Fehlers.
  - **CI-Status für alle Dienste** über `Forge::ci_status(repo, sha)`. Die Statuswörter der
    Dienste werden in `CiStatus::summarize` auf grün, läuft, rot oder keine Prüfungen abgebildet.
    GitHub fragt Statusmeldungen und Check-Runs ab (Actions melden sich nur als Check-Runs),
    Gitea/Forgejo den kombinierten Status, GitLab die Commit-Statusmeldungen, Bitbucket die
    Build-Statusmeldungen, Azure DevOps die Commit-Statusmeldungen.
  - **Laufende Agenten:** Sitzungen und geführte Abläufe melden Start und Ende an einen gemeinsamen
    Zustand in der App (`Agents`). Die Startseite und die Seitenleiste zeigen, welche Agenten in
    welchem Projekt arbeiten (auch in Unterordnern).
- **Folgen:** Die Startseite aktualisiert Lokales alle 30 Sekunden und den Git-Dienst alle zwei
  Minuten, damit keine Rate-Limits drohen. Pflege-Hinweise sind bewusst ruhig: Infos der
  Roadmap-Selbstkontrolle erscheinen nicht, nur Warnungen und Kritisches. Neue projektbezogene
  Bereiche bekommen den Ordner aus dem gewählten Projekt und speichern keinen eigenen.
