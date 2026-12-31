# ADR-0039: „Mein Produkt“, der durchgehende Weg von der Idee zum gepflegten Produkt

- **Status:** angenommen (2026-12-22), baut auf ADR-0030 (Forschung) und dem geführten Ablauf auf
- **Kontext:** Forschung, Roadmap, geführter Ablauf, Prüfungen und Pflege gab es einzeln. Wer
  noch nie programmiert hat, musste wissen, was wann zu drücken ist, und blieb bei
  Fehlschlägen, Nutzungsgrenzen und Neustarts stehen.
- **Entscheidung:**
  - **Ein Weg, vorhandene Teile (`devwerft_core::journey`):** Idee → Bild → Bestätigung →
    Plan → Bauen → Prüfen → Fertig. Der Mensch beschreibt die Idee und bestätigt einmal das
    Bild (abschaltbar). Danach läuft alles im Hintergrund über den bestehenden Ablauf.
  - **Gebaut wird abseits, übernommen nur Geprüftes:** Jede Aufgabe entsteht auf einem
    eigenen Branch und kommt erst mit grünen Prüfungen auf den Hauptstand. Jeder solche
    Stand ist ein Sicherungspunkt. Zurückgehen erzeugt einen neuen Commit, nichts geht
    verloren.
  - **Selbst weiterhelfen, dann erst fragen:** drei Anläufe je Aufgabe, danach wird sie
    zurückgestellt und der Rest weitergebaut. Nutzungsgrenzen und Netzausfälle werden
    abgewartet, nach einem Neustart geht es von selbst weiter. Gefragt wird nur bei
    festhängenden Aufgaben, Anmeldung, Budget, Geheimnissen und unlösbaren Problemen.
  - **Fertig heißt geprüft:** Bau, Tests und Abgleich mit bekannten Sicherheitslücken. Eine
    Lücke, die sich in drei Reparaturen nicht schließen lässt, wird sichtbar vermerkt und
    blockiert nicht.
  - **Pflege:** Einmal am Tag werden Prüfungen und Sicherheitslücken nachgesehen und
    Abhängigkeiten auf einem eigenen Branch aktualisiert. Schlägt danach etwas fehl, wird die
    Aktualisierung verworfen. Das läuft unabhängig vom Autopiloten, der nicht ungefragt
    eingeschaltet wird.
  - **Aussehen (ADR-0041):** Der Startstil wird schon bei der Idee gewählt und gilt in jedem
    Auftrag. Wer ihn während der Arbeit ändert, behält die Änderung auch dann, wenn der
    laufende Versuch scheitert.
  - **Einfache Ansicht:** Wer mit einer Idee beginnt, sieht nur „Mein Produkt“, „Übersicht“,
    „Design“, „Sicherung“ (ADR-0042) und „Einrichtung“. Alle Werkzeuge sind einen Klick entfernt.
- **Grenzen:**
  - Es wird nichts zu einem Dienst gepusht und nichts veröffentlicht. Das bleibt eine
    bewusste Entscheidung des Menschen.
  - Budgets gelten immer, auch ohne Rückfrage.
  - Nur Agenten mit den Stufen „nur lesen“ und „vorsichtig“ kommen infrage (nicht Kimi Code).
  - Installationen laufen ohne Installationsskripte der Pakete, jeder Befehl hat ein
    Zeitlimit.
  - Gearbeitet wird nur, solange DEVwerft läuft. Das Fenster darf zu sein.
- **Folgen:** Der Stand aller Wege liegt lokal in `journeys.json` im App-Datenordner. Der
  geführte Ablauf erkennt Prüfungen jetzt in jeder Runde neu, damit auch in anfangs leeren
  Projekten die gerade entstandenen Tests zählen.
- **Nachtrag (2026-12-24):** Kimi Code kommt ab Version 2.11 infrage, mit dem Abo aber nur begleitet (ADR-0081, ADR-0082).
- **Nachtrag (2026-12-24), keine Sackgassen:** Jeder Halt bietet seine Lösung an Ort und Stelle an: Budget
  erhöhen, neu anmelden, freigeben, Zugangsdaten nur auf dem Rechner behalten (`.git/info/exclude`). Nennt ein
  Text der einfachen Ansicht einen ausgeblendeten Bereich, ist der Name ein Knopf dorthin
  (`Pointed.svelte`, `sections.ts`). `sections.test.ts` scheitert, sobald ein Text das nicht tut, die Kernwege
  spielen jeden Halt durch. „Empfohlen“ heißt nur, was vorausgewählt ist. Hooks bleiben eine ausdrückliche
  Zustimmung (ADR-0008) und heißen deshalb nicht so.
- **Nachtrag (2026-12-31):** Die volle Ansicht fasst verwandte Bereiche in Einträgen mit Reitern zusammen (ADR-0115).
