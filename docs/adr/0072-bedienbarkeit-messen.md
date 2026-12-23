# ADR-0072: Gebaute Produkte auf Bedienbarkeit messen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0039 und ADR-0063
- **Kontext:** Barrierefreiheit stand nur als Satz im Auftrag an den Agenten. In einer Untersuchung
  war [keine von 90 mit Coding-Agenten gebauten Websites voll zugänglich](https://arxiv.org/html/2611.29822v1),
  und eine allgemeine Bitte um Nachbesserung kostete 19 Punkte bei der Funktion. Es braucht also
  eine Messung und eine Nachbesserung, die nichts kaputt macht.
- **Entscheidung (`devwerft_core::trial::usable`):**
  - **axe-core, eingebettet:** Die Regeln für WCAG 2.2 A und AA kommen unverändert von
    [axe-core](https://github.com/dequelabs/axe-core) (MPL-2.0, rund 650 KB). Die Datei liegt samt
    Lizenz im Kern, damit die Messung ohne Netz und ohne Node.js geht. Dependabot hebt die Version in
    `package.json`, `scripts/axe.test.mjs` schlägt an, bis die Datei nachgezogen ist. Regeln, die axe
    nur als gute Übung empfiehlt, bleiben aus.
  - **Eigener Tastaturdurchgang:** DEVwerft drückt echte Tabulatortasten und vergleicht mit allem, was
    auf die Maus reagiert. Gefunden werden unerreichbare Elemente, Fallen und fehlende Anzeige des
    Fokus. Gruppen mit Pfeiltasten, offene Dialoge und verborgene Kästchen gelten nicht als Fehler.
  - **Gemessen wird, wo etwas zu sehen ist:** Startseite am Computer und auf dem Handy, dazu die
    Seite am Ende jedes Klickwegs, jeweils hell und am Computer auch dunkel. Kosten für ein Modell
    entstehen dabei nicht.
  - **Kleiner, eigener Auftrag:** Hürden kommen erst dran, wenn sonst alles klappt, nie zusammen mit
    anderen Reparaturen. Der Auftrag nennt Element, Seite und Messwert und verbietet Umbauten.
  - **Erst nachsehen, dann übernehmen:** Noch auf dem Arbeitsbranch laufen alle Klickwege, die vorher
    klappten, und die Messung erneut. Bricht einer oder wird es nicht besser, bleibt der Hauptstand
    unberührt, und der zweite Versuch erfährt den Grund. Nach zwei Versuchen steht offen da, was fehlt.
  - **Eingetipptes zählt nicht als Beweis:** Ein Klickweg galt bisher auch dann als geglückt, wenn der
    erwartete Text nur noch in dem Feld stand, in das er getippt wurde. Eine Nachbesserung, die den
    Knopf daneben lahmlegt, wäre so nicht aufgefallen.
  - **Hält nie auf:** Ein Produkt mit Hürden wird fertig, heißt aber nicht „alles geprüft“.
  - **Ehrlich über Grenzen:** Die Oberfläche nennt, was nur Menschen beurteilen können, und Texte,
    deren Kontrast sich nicht messen ließ.
- **Verworfen:**
  - *Eigene Regeln statt axe-core:* Kontrast, Namen und Rollen richtig zu berechnen ist viel Arbeit
    und wäre schlechter geprüft.
  - *Lighthouse oder Pa11y:* brauchen Node.js und eine eigene Browsersteuerung.
  - *Klickwege ein zweites Mal nur mit der Tastatur:* Produkte mit Server haben eine gemeinsame
    Datenbank. Eine zweite Anmeldung mit derselben Adresse scheitert und sähe wie ein Fehler aus.
  - *Hürden halten „Fertig“ auf:* Auch eine Messung kann irren und soll nichts endlos aufhalten.
- **Grenzen:** Ob ein selbst gebauter Knopf auf die Eingabetaste reagiert, wird nicht geprüft, nur ob
  er erreichbar ist. Ein eigener Schalter für hell und dunkel wird nicht umgelegt; gemessen wird, was
  die Einstellung des Geräts zeigt. Eingebettete Rahmen bleiben außen vor. Die Messung ist kein
  Nachweis nach dem Barrierefreiheitsstärkungsgesetz.
- **Folgen:** Bestehende Produkte misst die nächste Pflege, höchstens zwei Nachbesserungen kosten
  Kontingent. Startvorlagen müssen die Messung bestehen, ein Test in `tests/trial.rs` prüft das.
