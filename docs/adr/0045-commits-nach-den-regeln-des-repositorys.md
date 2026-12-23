# ADR-0045: Commits nach den Regeln des Repositorys

- **Status:** angenommen (2026-12-23), ergänzt ADR-0004, ADR-0019, ADR-0020, ADR-0028 und ADR-0043
- **Kontext:** Commits entstanden direkt mit libgit2. Das kennt weder Hooks noch Signaturen noch
  Git LFS. In solchen Repositories entstanden still falsche Commits: ungeprüft, unsigniert oder mit
  dem vollen Inhalt statt eines LFS-Zeigers. Umgekehrt lief bei Push und Merge das installierte Git
  und startete Hooks außerhalb der Abschottung. Hooks wie `.husky/pre-commit` liegen aber im
  Projekt, ein Agent kann sie ändern.
- **Entscheidung:**
  - **Das installierte Git schreibt**, libgit2 liest. Bereitstellen, Commit, Amend, Merge, Tag,
    Branchwechsel, Verwerfen und neue Arbeitskopien laufen über `git`. Signiert wird nach den
    Einstellungen des Nutzers. Scheitert das, gibt es keinen Commit statt eines unsignierten.
  - **Git selbst startet nie einen Hook** (`core.hooksPath=/dev/null`, Hooks aus den Einstellungen
    ab Git 2.54 abgeschaltet). Die App führt sie an der richtigen Stelle selbst aus, abgeschottet
    wie jeden Code aus dem Projekt. Der Commit läuft danach außerhalb, denn der Schlüssel zum
    Signieren ist in der Abschottung nicht sichtbar.

    | Vorgang | Hooks |
    |---|---|
    | Commit, Amend | `pre-commit`, `prepare-commit-msg`, `commit-msg`, `post-commit` |
    | Merge, Pull | `pre-merge-commit`, dann wie Commit, `post-merge` |
    | Rebase | `pre-rebase` |
    | Push | `pre-push` |

  - **LFS-Inhalte überträgt die App selbst** vor dem Push. Dem Hook von Git LFS fehlt abgeschottet
    die Anmeldung. Das Token bekommt nur der Server, zu dem gepusht wird, auch wenn `.lfsconfig`
    eine andere Adresse nennt.
  - **Submodule:** Bereitstellen lehnt ungesicherte Änderungen im Submodul ab, ebenso fremde
    Repositories ohne `.gitmodules`. Ein Push verlangt, dass der Stand des Submoduls schon auf einem
    Server liegt. Geprüft wird mit libgit2, weil die Einstellungen eines Submoduls nicht vor Agenten
    geschützt sind und `git` darin hinterlegte Befehle ausführen könnte.
  - **Ohne installiertes Git** arbeitet libgit2 weiter, aber nur in Repositories ohne solche Regeln.
    Sonst sagt die App, dass Git fehlt.
  - **Vorher statt nachher:** Unter „Git“ steht vor dem Commit, was gilt und was ihn verhindert. Der
    geführte Ablauf prüft beim Start, ob ein Commit überhaupt möglich ist.
  - **Ein ablehnender Hook** ist im geführten Ablauf eine rote Prüfung: Der Agent bessert nach.
- **Folgen und Grenzen:**
  - Hooks sehen nur das Projekt und die Werkzeuge. Braucht einer mehr, hilft ein freigegebener
    Ordner in den Schutz-Einstellungen. Eigene Hook-Ordner des Nutzers außerhalb des Projekts sind
    für den Aufruf lesbar.
  - Unter Windows und mit Landlock gelten die Grenzen aus ADR-0043.
  - `post-checkout`, `post-rewrite` und die Hooks einzelner Commits bei Rebase und Cherry-Pick
    laufen nicht.
  - `pre-push` bekommt als Stand des Servers den zuletzt geholten.
  - Fragt ein Signaturprogramm im Terminal nach dem Passwort, scheitert es. Ein grafisches Fenster
    oder ein Agent (`gpg-agent`, `ssh-agent`) funktioniert.
  - Arbeitskopien füllen Submodule nicht automatisch.
