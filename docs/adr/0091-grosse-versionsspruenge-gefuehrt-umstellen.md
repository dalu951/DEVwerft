# ADR-0091: Große Versionssprünge geführt umstellen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0009 und ADR-0028, stützt sich auf ADR-0046,
  ADR-0052, ADR-0076, ADR-0083 und ADR-0084
- **Kontext:** Die Repo-Pflege nennt neue Hauptversionen, macht sie aber nicht. Der Code muss dafür
  meist mit geändert werden, und genau da bleiben Projekte stehen. In einem Vergleich mit 203 echten
  Aktualisierungen lösten Agenten rund die Hälfte ([arXiv 2608.30300](https://arxiv.org/html/2608.30300)).
  Scheitern ist also normal. Es muss sichtbar sein und darf nichts kosten außer dem Lauf.
- **Entscheidung:**
  - **Ein eigener Ablauf (`devwerft_core::upgrade`)**, gestartet vom Menschen für ein Paket. Die
    Reihenfolge gibt DEVwerft vor: Kopie anlegen, vorher prüfen, Fundstellen und Anleitung sammeln,
    Plan, Version anheben, Schritte mit je einem Commit, prüfen, Reste suchen.
  - **Nur in einer Arbeitskopie** auf dem neuesten Stand des Hauptbranches. Projektordner und
    Hauptbranch ändern sich nie. Am Ende steht ein Branch, aus dem der Mensch auf Klick einen Pull
    Request macht. Von selbst wird nichts übertragen.
  - **Erst messen, dann bezahlen:** Die Prüfungen laufen vor dem ersten Auftrag. Gibt es keine oder
    sind sie schon rot, endet es dort, denn danach ließe sich kein Erfolg feststellen. Lint darf
    vorher rot sein, dann zählt er auch nachher nicht.
  - **DEVwerft hebt die Version an, nicht der Agent:** Manifest und Sperrdatei ändern die Werkzeuge
    der Paketwelt. Pakete, die mit müssen, nennt der Plan. Welche Version davon infrage kommt,
    entscheidet die Wartefrist (ADR-0052).
  - **Anleitung:** Aus dem Verzeichnis kommt die Adresse des Quellcodes, von dort Umstiegsanleitung,
    Änderungsliste und Versionshinweise zwischen alter und neuer Version. Ist es zu viel, kommen die
    Abschnitte mit, die zu den Fundstellen passen. Es ist fremder Text und geht nur über
    `devwerft_core::foreign` in den Auftrag. In der Kopie liegen deshalb keine Geheimdateien.
    Anders als nach Ereignissen (ADR-0077) laufen danach trotzdem Prüfungen: Der Text stammt von den
    Herausgebern des Pakets, dessen Code gleich ohnehin läuft, und der Mensch hat den Lauf gewollt.
  - **Reste sucht DEVwerft:** Der Plan nennt die alten Schreibweisen. DEVwerft sucht sie wörtlich im
    ganzen Projekt, vorher und nachher. Danach liest der Agent die Änderungen noch einmal in einer
    neuen Unterhaltung. Ein Treffer darf nur bleiben, wenn er dabei begründet wird.
  - **Fertig heißt:** Jede Prüfung, die vorher grün war, ist es wieder, die neue Version steht in der
    Sperrdatei, kein Rest ist offen. Verlorene Tests und neu stummgeschaltete Prüfungen fragt
    DEVwerft einmal nach. Was bleibt, steht als Hinweis im Ergebnis und im Pull Request (ADR-0083).
  - **Ehrlich aufhören:** Nach vier Nachbesserungen oder wenn eine nichts mehr ändert, ist Schluss.
    Das Ergebnis nennt den Grund und die roten Prüfungen. Auch der Agent darf aufgeben. Die Kopie
    bleibt zum Ansehen, bis der Mensch sie verwirft.
- **Verworfen:**
  - *Im Autopiloten ohne Aufsicht:* Es kostet Geld, und jedes zweite Mal klappt es nicht.
  - *Alle Hauptversionen auf einmal:* Geht etwas schief, ist nicht zu sehen, woran es liegt.
  - *Umbauskripte der Anbieter (Codemods) starten:* fremder Code mit Schreibrecht, je Paket anders.
    Der Agent kann ihre Regeln aus der Anleitung lesen.
  - *Den Agenten die Reste allein suchen lassen:* Er übersieht, was er beim Ändern übersehen hat.
- **Grenzen:**
  - Cargo, npm, pnpm, Yarn und Python mit uv, Poetry oder `requirements.txt`. Für PHP und Ruby kennt
    DEVwerft keine Prüfungen, bei Go steckt die Hauptversion im Namen des Moduls.
  - Anleitungen nur von GitHub. Ohne Fund arbeitet der Agent mit den Quellen im Paket, das Ergebnis
    sagt das.
  - Was keine Prüfung abdeckt, kann anders laufen als vorher, etwa das Aussehen.
  - Projekte, deren Tests eine `.env` brauchen, scheitern schon vor dem ersten Auftrag.
  - Beendet man die App, bricht der Lauf ab. Die Kopie bleibt, weiter geht es nur von vorn. *Ersetzt durch
    [ADR-0157](0157-umstellung-nach-neustart-fortsetzen.md): Es geht am letzten fertigen Schritt weiter.*
