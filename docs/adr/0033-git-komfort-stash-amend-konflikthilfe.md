# ADR-0033: Git-Komfort: Commit-Details, Stash, Verwerfen, Amend und Agent-Konflikthilfe

- **Status:** angenommen (2026-12-22)
- **Kontext:** Nach dem lokalen Git-Grundgerüst und dem Remote-Abgleich (ADR-0020) fehlten im
  Alltag vier Funktionen: Commit-Diffs im Verlauf ansehen, einzelne ungesicherte Dateien
  verwerfen, den letzten Commit nachbessern (Amend) und Stashes verwalten. Außerdem benannte
  PR #40 die Übergabe ungelöster Konflikte an einen Agenten als Folgeidee.
- **Entscheidung:**
  - `Repo::commit_detail` liest Metadaten, geänderte Dateien (inkl. Zeilen-Zähler) und einen
    auf 200 KB begrenzten Unified Diff über libgit2 (`diff_tree_to_tree`, auch für Root-Commits).
  - `Repo::discard_file` prüft relative Pfade strikt (`check_relative`, kein `..`, kein `.git`),
    stellt versionierte Dateien über `checkout_index` wieder her und entfernt ungetrackte Dateien
    gezielt.
  - `Repo::commit_amend` bessert `HEAD` nur bei sauberem Repository-Zustand (kein laufender
    Merge/Rebase) und nicht-leerer Nachricht nach.
  - Neues Modul `git::stash` nutzt das installierte `git` direkt ohne Shell (`stash push --`,
    `stash list`, `apply`, `pop`, `drop`). Indizes sind typisiert (`usize`).
  - `conflict_agent_brief` erzeugt einen klaren Auftrag für einen Agenten zur Konfliktlösung im
    Projektordner und übergibt ihn über `pendingTask.svelte.ts` an eine freie Sitzung.
- **Folgen:** Alle alltäglichen Git-Aktionen laufen ohne zweites Werkzeug in DEVwerft; riskante
  Aktionen (Verwerfen, Stash löschen) verlangen eine Bestätigung in der Zeile.
