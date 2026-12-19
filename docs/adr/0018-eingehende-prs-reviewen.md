# ADR-0018: Eingehende Pull/Merge Requests mit Agenten reviewen

- **Status:** angenommen (2026-12-19)
- **Kontext:** Offene PRs/MRs bei allen verbundenen Git-Diensten sollen von einem Agenten
  geprüft werden, auf Knopfdruck oder automatisch, und das Ergebnis soll als Kommentar
  beim Dienst landen. Die Review-Arbeitsweise von ECC (code-review, security-review) läuft
  im Hintergrund mit, die Oberfläche zeigt keine ECC-Begriffe (ADR-0008).
- **Entscheidung:**
  - **Diff lokal statt per API:** Devwerft holt den PR mit dem installierten `git` nach
    `refs/devwerft/review/<nr>` (Ziel-Branch nach `…-<nr>-base`) und bildet den Diff mit
    `git diff base...head`. Das funktioniert bei allen Diensten gleich, auch für große PRs,
    und der Arbeitsordner bleibt unberührt. Refs: GitHub/Gitea `refs/pull/<nr>/head`,
    GitLab `refs/merge-requests/<nr>/head`, Bitbucket Data Center
    `refs/pull-requests/<nr>/from`; Bitbucket Cloud und Azure DevOps holen den Quell-Branch
    (PRs aus Forks dort nicht). Token wie beim Veröffentlichen nur für den Aufruf
    (Credential-Helper aus Umgebungsvariablen), bei SSH greifen die Schlüssel des Nutzers.
  - Sperrdateien (`Cargo.lock`, `package-lock.json` …) bleiben draußen, der Diff wird bei
    80 000 Zeichen am Zeilenende gekürzt; das Review sagt dann, dass nur der Anfang geprüft ist.
  - **Agent** wie im geführten Ablauf (`HarnessAgent`), immer „Nur lesen“. Gewählt wird je
    Projekt, angeboten werden nur Agenten, die nur lesend arbeiten können. Die Antwort ist
    JSON (Urteil, Zusammenfassung, Befunde mit Schwere, Datei, Zeile); Devwerft liest es auch
    aus Codeblöcken und hebt das Urteil auf „Nachbessern“, sobald ein kritischer oder hoher
    Befund dabei ist. Ohne verwertbares JSON wird die Antwort selbst zur Zusammenfassung.
  - **Zurückschreiben** als ein allgemeiner Kommentar (Markdown-Tabelle) über
    `Forge::comment_on_pull_request` bei allen Diensten. Vor dem Senden kann der Nutzer
    einzelne Befunde streichen. Zeilenkommentare folgen später, weil jede API andere
    Positionsangaben verlangt.
  - **Automatisch:** Ein Hintergrund-Thread schaut alle zehn Minuten (erstmals 30 s nach dem
    Start) in alle Projekte, bei denen „automatisch prüfen“ an ist, prüft neue PRs und neue
    Commits (Vergleich des geholten Stands mit dem letzten Review), keine Entwürfe und wahlweise
    keine eigenen PRs. Senden ohne Rückfrage ist eine eigene Einstellung und standardmäßig aus.
    Knopf und Hintergrund sperren sich je PR gegenseitig.
  - **Ablage:** Einstellungen und die letzten drei Reviews je PR in
    `.git/devwerft/reviews.json`, also nie im Commit.
- **Folgen:** Der Autopilot (A2) kann den Hintergrund-Thread später in seine Zeitpläne
  übernehmen. Ohne verbundenes Konto für das `origin`-Remote gibt es keine Reviews.
