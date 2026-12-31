# ADR-0156: Sammel-Updates bei roter CI zerlegen und frisch halten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0028, ADR-0052 und ADR-0124
- **Kontext:** Der Autopilot legt alle Updates in einen Vorschlag, und solange einer offen ist, entsteht kein neuer.
  Macht ein einziges Paket die CI rot, hält es alle anderen auf, auch Sicherheitskorrekturen. Paket für Paket
  versuchte DEVwerft es bisher nur, wenn schon das Auflösen scheiterte. Außerdem veralten offene Vorschläge.
- **Optionen:** ein Vorschlag je Paket (viele CI-Läufe, viele Konflikte in derselben Sperrdatei) · die Tests des
  Projekts hier auf dem Rechner laufen lassen (andere Umgebung als die CI, neuer Code liefe ohne Aufsicht) · im selben
  Vorschlag durch Halbieren suchen
- **Entscheidung:** Der dritte Weg, je Projekt abschaltbar und ab Werk an (`Settings::mend_updates`).
  - **Erst Zufall ausschließen.** Die roten Prüfungen laufen einmal neu, wenn das nichts ausliefert (ADR-0123). War
    schon der Hauptzweig rot, beginnt keine Suche.
  - **Halbieren zwischen „grün“ und „rot“.** DEVwerft baut den Vorschlag mit einem Teil der verdächtigen Pakete neu und
    lässt die CI urteilen. Es vergleicht dabei, was sich wirklich bewegt hat, nicht was es bestellt hat: Oft zieht ein
    Paket andere mit. Lassen sich mehrere nur zusammen bewegen, gelten sie gemeinsam als Fund.
  - **Derselbe Ausgangspunkt.** Während der Suche bleiben Commit des Hauptzweigs und Stand der Verzeichnisse fest
    (`Made`, `Inspector::as_of`). Sonst käme mit jedem Bau etwas Neues dazu.
  - **Kein Verdacht ohne Beleg.** War die CI weder auf dem Hauptzweig noch in der Suche je grün, wird kein Paket
    zurückgelegt. Dann steht der ganze Vorschlag wieder da und bleibt beim Menschen.
  - **Höchstens zehn weitere CI-Läufe je Vorschlag** (`MOST_RUNS`), samt Neustart und letztem Stand. Reicht das nicht,
    bleibt der größte Teil stehen, der schon grün war, und ein Kommentar nennt, was fehlt.
  - **Zurückgelegt heißt: diese Version nicht noch einmal.** `Shelved` nennt Paket, Versionen, rote Prüfungen und den
    Vorschlag. Erscheint eine andere Version, kommt das Paket wieder mit. „Wieder zulassen“ gibt es sofort frei.
  - **Frisch halten.** Bei Konflikt, verlangtem neuestem Stand oder roter CI baut DEVwerft den Vorschlag auf dem
    neuen Hauptzweig neu, danach in immer größeren Abständen. Sonst nach sieben Tagen. Bleibt nichts zu aktualisieren,
    schließt es ihn.
  - **Nie über fremde Arbeit.** Steht der Zweig nicht mehr beim gemerkten Commit, rührt DEVwerft ihn nicht an. Beim
    Ersetzen nennt es dem Dienst den erwarteten Commit (`--force-with-lease` mit Kennung), ein Commit im letzten
    Moment lässt es scheitern. Ein Entwurf gilt ebenfalls als übernommen.
  - **Zwischenstände führt DEVwerft nie selbst zusammen.** Ein Mensch kann es, sie sind dann grün oder rot wie jeder
    andere Vorschlag.
- **Grenzen:** Braucht `Landing`, deshalb nicht bei Bitbucket. Nachgesehen wird alle zehn Minuten, solange DEVwerft
  läuft; eine Suche dauert so viele CI-Läufe lang. Zufällig rote Tests mitten in der Suche können ein falsches Paket
  treffen, es wartet dann bis zur nächsten Version oder bis zum Klick. Stören zwei Pakete nur gemeinsam, wird eines
  zurückgelegt. Ein Neubau verwirft Freigaben, wenn der Dienst das bei neuen Commits so handhabt. Yarn 1 bewegt nur
  direkt genannte Pakete.
- **Folgen:** Wer eine Paketwelt ergänzt, führt den ersten Durchgang über `Bench::all_at_once` und die übrigen über
  `Bench::attempt`, sonst gilt `Scope` dort nicht. Vorschläge ersetzt nur `Repo::replace_remote_branch`.
