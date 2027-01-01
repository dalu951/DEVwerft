# ADR-0124: Geprüfte Updates selbst zusammenführen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0028 und ADR-0052
- **Kontext:** Der Autopilot schlägt Updates als Pull Request vor. Zusammenführen musste sie bisher immer ein Mensch,
  auch wenn nichts daran zu entscheiden war. So bleiben sie liegen, und solange einer offen ist, entsteht kein neuer.
- **Optionen:** das automatische Zusammenführen der Dienste einschalten (kennt weder unsere Größe der Versionssprünge
  noch den Stand, den DEVwerft geprüft hat, und fehlt in vielen privaten Repositories) · jeden Update-Vorschlag
  zusammenführen, auch von Dependabot · nur eigene Vorschläge, mit Prüfung in DEVwerft und beim Dienst
- **Entscheidung:** Der dritte Weg, je Projekt einschaltbar und ab Werk aus (`Settings::merge_updates`).
  - **Nur eigene Vorschläge.** Beim Anlegen merkt sich der Autopilot Nummer, Zweig, Ziel und Commit
    (`autopilot::OwnProposal`). Steht der Zweig woanders, hat jemand daran gearbeitet, und der Vorschlag bleibt liegen.
  - **Nur kleine Sprünge.** `step_size` vergleicht die Sperrdateien vor und nach dem Update, auch bei indirekten
    Paketen. Unter 1.0 zählt die zweite Stelle, Vorabversionen gelten als Sprung. Verrät die Datei nichts, bleibt der
    Vorschlag liegen. Die Wartefrist gilt schon beim Anlegen.
  - **Nur bei grüner CI auf genau diesem Commit,** frühestens zehn Minuten nach dem Anlegen, weil sich manche
    Prüfungen verspätet melden. Keine oder nur übersprungene Prüfungen zählen nicht als grün. Ist der Hauptzweig
    selbst rot, wartet der Vorschlag, denn sonst sagte er danach nichts mehr aus.
  - **Regeln des Repositories gelten immer.** DEVwerft fragt sie ab (`forge::Landing`), auch bei Konten, die sie
    übergehen dürften. Hat ein Mensch die verlangte Freigabe erteilt, geht es weiter. Im Zweifel nicht.
  - **Der Dienst prüft den Commit noch einmal selbst.** Die Anfrage nennt ihn, ein Commit im letzten Moment lässt sie
    scheitern. Beide Bitbucket bieten das nicht verlässlich, dort bleibt alles beim Vorschlag.
  - **Immer nur ein Update auf einmal.** Danach beobachtet DEVwerft die CI des Hauptzweigs. Bleibt sie mindestens zehn
    Minuten rot, auch auf dem neuesten Stand, legt es die Rücknahme als Vorschlag an und schaltet das
    Zusammenführen in diesem Projekt aus. Sonst käme dasselbe Update gleich wieder. Die Rücknahme führt nur ein
    Mensch zusammen.
  - **Der Verlauf nennt jedes Zusammenführen,** wie es ausging, und bei offenen Vorschlägen den Grund fürs Warten. Eine
    Mitteilung gibt es nur, wenn der Hauptzweig rot wird.
- **Grenzen:** Nachgesehen wird alle zehn Minuten, solange DEVwerft läuft. Vorschläge von Dependabot, Renovate und aus
  älteren Fassungen von DEVwerft bleiben beim Menschen. Veröffentlicht ein Projekt bei jedem Commit auf dem
  Hauptzweig, geht auch das Update online; das steht am Schalter. Beobachtet wird höchstens sieben Tage, ohne CI auf
  dem Hauptzweig einen Tag. Repariert der CI-Wächter (ADR-0025) den Hauptzweig, können Reparatur und Rücknahme
  nebeneinander als Vorschlag liegen. Der zusammengeführte Zweig bleibt beim Dienst, wenn der ihn nicht selbst löscht.
- **Folgen:** Wer einen Git-Dienst ergänzt, erfüllt `Landing` nur, wenn er genau einen Commit zusammenführen kann, und
  liefert `Gate::Free` nur, wenn der Dienst das ausdrücklich sagt.
