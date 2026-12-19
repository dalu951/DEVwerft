# ADR-0019: Parallele Agenten in Git-Worktrees

- **Status:** angenommen (2026-12-19)
- **Kontext:** Mehrere Agenten sollen gleichzeitig am selben Projekt arbeiten, ohne sich
  gegenseitig Dateien zu überschreiben. Der Projektordner des Nutzers soll dabei unberührt
  bleiben, bis er die Arbeit übernimmt. ECC bleibt unsichtbar (ADR-0008).
- **Entscheidung:**
  - Jeder parallele Agent bekommt einen **Git-Worktree** mit eigenem Branch
    `devwerft/<kurzname>`, abgezweigt vom aktuellen Stand des Projekts. Umgesetzt mit libgit2
    hinter `Repo` (`add_worktree`, `worktrees`, `commit_worktree`, `merge_worktree`,
    `remove_worktree`), ohne System-Git.
  - Die Arbeitskopien liegen im lokalen App-Datenordner (`arbeitskopien/<projekt>-<hash>/`),
    nicht im Projektordner, damit sie weder in `git status` noch in Suchen auftauchen.
  - Aufgabe, Agent und Basis-Branch stehen in der Git-Konfiguration des Branches
    (`branch.<name>.description`, `devwerft-task`, `devwerft-agent`, `devwerft-base`). So
    überleben sie einen Neustart der App ohne eigene Datei.
  - **Übernehmen:** offene Änderungen werden als ein Commit gesichert, dann wird in den
    Basis-Branch vorgespult oder ein Merge-Commit angelegt. Bei Konflikten wird nichts
    verändert; die Oberfläche bietet an, den Agenten den Konflikt in seiner Arbeitskopie lösen
    zu lassen (`git merge <basis>`, mindestens „Selbstständig“). Nach dem Übernehmen werden
    Arbeitskopie und Branch aufgeräumt. Der Projektordner darf dafür keine ungesicherten
    Änderungen an versionierten Dateien haben.
  - **Verwerfen** entfernt die Arbeitskopie, wahlweise mit oder ohne Branch.
  - Laufende Agenten zählen zum Projekt (`Repo::main_root`), auch wenn sie in einer
    Arbeitskopie arbeiten. Ihr Verlauf liegt in einem Store außerhalb der Ansicht, damit sie
    beim Wechsel der Ansicht weiterlaufen.
  - Projektbezogene Einrichtung (Kimi Code, Gemini CLI) läuft beim ersten Start in der
    Arbeitskopie automatisch wie in jedem Projektordner.
- **Folgen:** Kein Sperren nötig, Agenten können unbegrenzt parallel laufen. Abhängigkeiten
  (z. B. `node_modules`) werden pro Arbeitskopie neu installiert. Ein späterer Wechsel auf
  gitoxide betrifft nur `git/worktree.rs`.
