# ADR-0100: Nur Git schreibt den Index

- **Status:** angenommen (2026-12-24), ergänzt ADR-0045
- **Kontext:** Unter Windows blieb in der CI einmal eine Sperrdatei nach einer fertigen Umstellung
  offen (ADR-0091): Sie fehlte im Commit, ohne Meldung. Nachgestellt ist die Ursache auch unter Linux,
  auch mit git2 0.21. Um Änderungen schnell zu finden, vergleicht Git Größe und Zeit einer Datei mit dem
  Eintrag im Index. Das übliche `git` vergleicht Zeiten nur auf die Sekunde, libgit2 genauer. Gegen
  Änderungen in derselben Sekunde sichern sich beide beim Schreiben des Index ab, aber jedes nach seiner
  eigenen Genauigkeit. Es ging schief, wenn alles zusammenkam:
  1. `git` trägt eine Datei ein, etwa beim Anlegen einer Arbeitskopie.
  2. Noch in derselben Sekunde ändert sie jemand, und sie bleibt gleich groß (`18.3.0` wird `19.2.0`).
  3. libgit2 schreibt den Index in einer späteren Sekunde neu, etwa beim Zurücknehmen einer anderen Datei.
  4. `git add` hält die Datei für unverändert und lässt sie aus. libgit2 zeigt sie weiter als offen.

  Betroffen waren Commits in Arbeitskopien mit zurückgehaltenen Dateien, Commits einzelner Dateien, das
  Zurücknehmen aus dem Index und das Annehmen, Zurücknehmen und Ablehnen einzelner Abschnitte.
- **Optionen:** nur den Test wiederholen (der Commit bliebe unvollständig) · vor jedem `git add` alle
  Dateien neu einlesen (langsam in großen Projekten) · nach jedem Schreiben mit libgit2 verdächtige
  Einträge entwerten (jeder neue Aufruf müsste daran denken) · den Index nur noch von `git` schreiben
  lassen
- **Entscheidung:**
  - **Ist `git` installiert, schreibt nur `git` den Index.** Das Zurücknehmen läuft über `git reset`.
  - **Abschnitte** rechnet libgit2 im Speicher aus, `git update-index` trägt das Ergebnis ein.
  - **Beim Ablehnen** schreibt libgit2 nur die Datei, nicht mehr den Index.
  - **Ohne installiertes `git`** arbeitet libgit2 allein und bleibt mit sich selbst einig.
  - `tests/git_racy.rs` stellt die Zeiten fest ein und prüft jeden dieser Wege, ohne auf Zufall zu warten.
- **Grenzen:** `Repo::abandon_branch` wechselt weiter mit libgit2. Das ist unbedenklich, weil es alle
  versionierten Dateien zurücksetzt. Schreibt ein anderes Programm mit libgit2 in denselben Index, kann
  `git` eine Änderung weiterhin übersehen. Sie bleibt dann als offen sichtbar.
- **Folgen:** Neuer Code ruft mit installiertem `git` weder `Index::write` noch `reset_default`, `apply`
  oder `checkout_*` auf, wenn das den Index des Projekts schreibt.
