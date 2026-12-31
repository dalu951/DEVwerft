# ADR-0160: Neue Versionen vorbereiten, sobald es sich lohnt

- **Status:** angenommen (2026-12-31), ergänzt ADR-0028, ADR-0124 und ADR-0156
- **Kontext:** DEVwerft kann ein Release anlegen, wenn jemand daran denkt. Bisher gab es dafür nur einen Hinweis in der
  Übersicht ab zehn Commits. Fertige Verbesserungen und sogar Sicherheitskorrekturen bleiben deshalb liegen.
- **Optionen:** nur deutlicher erinnern (die Arbeit bleibt) · selbst veröffentlichen (nicht umkehrbar, gehört dem
  Menschen) · Nummer und Änderungsliste als Vorschlag vorbereiten, den Tag setzt ein Mensch
- **Entscheidung:** Der dritte Weg, als Teil des Autopiloten je Projekt und dort ab Werk an
  (`Settings::prepare_versions`, Ablauf in `care::autopilot::version`).
  - **Nie ein Tag, nie eine Veröffentlichung.** Der Autopilot überträgt nur seinen Zweig `pflege/version-…`. Auch
    zusammengeführt wird der Vorschlag nur von Menschen.
  - **Wann es sich lohnt:** Eine Sicherheitskorrektur löst sofort aus, ob als Commit gekennzeichnet oder weil eine
    Paketlücke aus dem letzten Release jetzt geschlossen ist (Vergleich über OSV). Sonst ab zehn Commits oder wenn eine
    Verbesserung 14 Tage liegt. Reine Wartung löst nichts aus. Der Hauptzweig muss grün sein.
  - **Ein Vorschlag, der wächst.** Neues kommt höchstens alle sechs Stunden dazu, denn jedes Mal läuft die CI.
    Sicherheitskorrekturen kommen sofort. Hat niemand am Zweig gearbeitet, baut DEVwerft ihn auf dem neuesten Stand
    neu und ersetzt ihn nur, wenn dort noch der erwartete Commit steht (`Repo::replace_remote_branch`).
  - **Texte von Menschen bleiben stehen.** Liegt ein fremder Commit auf dem Zweig, holt DEVwerft den Hauptzweig per
    Merge dazu und ergänzt nur neue Zeilen im Abschnitt (`changelog::grow`). Eine von Hand gewählte Nummer bleibt. Ist
    die Beschreibung geändert, steht Neues in einem Kommentar. Bei einem Konflikt wartet DEVwerft auf den Menschen.
  - **Absagen gelten.** Wird der Vorschlag geschlossen, zählt nur noch, was danach kommt. Ein Entwurf gilt als
    übernommen.
  - **Kein Modell schreibt mit.** Der Text entsteht aus den Commits. Er kostet nichts, erfindet nichts, und fremde
    Commit-Texte erreichen keinen Agenten.
  - **Der Tag landet auf dem richtigen Commit.** Steht die Version schon im Projekt, setzt der Reiter „Releases“ nur den
    Tag, und zwar auf den Commit, mit dem sie ankam. Was danach kam, gehört zur nächsten Version.
- **Grenzen:** Nur für Projekte mit mindestens einem Versions-Tag. Projekte mit eigenem Werkzeug (Changesets,
  release-please, semantic-release, release-plz) bleiben unberührt. Bitbucket bietet nicht, was dafür nötig ist.
  Nachgesehen wird alle zehn Minuten, solange DEVwerft läuft. Neue Tags kennt es erst nach dem nächsten Holen. Wird kurz
  vor dem Wachsen zusammengeführt, kann im Text etwas fehlen, das im Stand schon steckt. Ein Neubau kann Freigaben
  verfallen lassen, wenn der Dienst das so handhabt. Die Änderungsliste ist so verständlich wie die Commits.
- **Folgen:** Wer Abschnitte im Changelog schreibt, nimmt `care::changelog`. Wer eine Version anlegt, beachtet
  `ReleasePlan::prepared`.
