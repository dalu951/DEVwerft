# ADR-0079: Unterbrochene Arbeit fortsetzen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0012, ADR-0018, ADR-0019, ADR-0049 und ADR-0062
- **Kontext:** Abos haben Nutzungsgrenzen. Erreichte ein Agent seine, endete die Sitzung mit einer
  englischen Fehlermeldung, und der Mensch musste selbst wiederkommen. Beendete er die App mitten im
  geführten Ablauf, begann alles wieder bei der Planung. Parallele Agenten verloren nach einem
  Neustart ihren Verlauf.
- **Entscheidung:**
  - **Grenze mit Uhrzeit:** `harness::limit` liest aus Meldung und Zeitangabe des Agenten, dass eine
    Nutzungsgrenze erreicht ist und bis wann. Daraus wird `SessionEvent::Limit { until }`, immer direkt
    vor dem gescheiterten Ende. Nennt der Agent keine Zeit, bleibt sie offen, statt geraten zu werden.
  - **Nur auf Wunsch:** Von selbst geht nichts weiter. Ein Klick merkt genau eine Fortsetzung vor, eine
    Minute nach dem Ende der Grenze oder, ohne bekannte Zeit, in einer Stunde. Stößt sie wieder an eine
    Grenze, fragt die App neu. Macht der Mensch vorher selbst weiter, verfällt die Vormerkung.
  - **Im Budget:** Was vorgemerkt war, startet mit `BudgetRule::Strict`, denn niemand schaut zu. Reicht
    das Budget nicht, steht der Grund in „Wartet auf dich“.
  - **Nicht zu spät:** Vormerkungen überstehen einen Neustart. War die App mehr als zwölf Stunden über
    die Zeit aus, startet nichts mehr, sondern der Posteingang erinnert daran.
  - **Ablauf mit Tagebuch:** Nach jedem fertigen Schritt speichert der geführte Ablauf in seinem Verlauf
    Branch, Plan, Commit, Unterhaltung und Verbrauch (`flow::progress`). Fertig ist ein Schritt erst,
    wenn DEVwerft ihn geprüft hat. Der angefangene Schritt beginnt neu, mit den Dateien, die daliegen,
    und einem Hinweis an den Agenten.
  - **Der Stand muss stimmen:** Vor dem Fortsetzen prüft der Ablauf Branch und Commit. War schon alles
    geprüft und haben sich Dateien seitdem geändert, läuft die Abschluss-Prüfung noch einmal. Dafür
    hält er Stände in demselben Speicher fest wie freie Sitzungen (ADR-0075).
  - **„Mein Produkt“** geht wie bisher von selbst weiter (ADR-0039), jetzt am letzten geprüften Schritt
    der angefangenen Aufgabe (`journey::draft`). Das Aufräumen auf den Hauptstand bleibt, der
    Arbeitsbranch kommt danach zurück. Hat sich der Hauptstand geändert, etwa durch eigene Änderungen
    oder einen Wunsch, beginnt die Aufgabe neu, denn auch ihr Plan ist dann überholt. Nennt der Agent
    das Ende einer Grenze, wird vorher nicht mehr probiert.
  - **Vergessene Unterhaltung:** Kennt der Agent die alte Unterhaltung nicht mehr, beginnt er eine neue
    und bekommt Ziel und Plan mit.
  - **Parallele Agenten** haben je Arbeitskopie einen gespeicherten Verlauf. Er verschwindet mit ihr.
- **Kimi Code nur von Hand:** Die [Regeln von Kimi](https://www.kimi.com/code/docs/en/kimi-code/community-guidelines.html)
  verbieten mit dem Abo Läufe, bei denen niemand dabei ist. DEVwerft weiß noch nicht, ob ein Agent mit
  Abo oder API-Schlüssel läuft. Bis dahin gilt für Kimi immer das Strengere
  (`HarnessKind::works_unattended`). *Ersetzt durch [ADR-0081](0081-konten-und-abo-regeln-je-agent.md):
  DEVwerft erkennt jetzt die Anmeldung.*
- **Geprüft** mit Claude Code 2.1.357 und einem nachgebauten Dienst: Mit Abo nennt es die Uhrzeit, mit
  API-Schlüssel nicht. Die App wurde unter Linux mit einem nachgebauten Agenten durchgespielt: Grenze in
  freier Sitzung, Arbeitskopie, Ablauf und „Mein Produkt“, dazu hartes Beenden mitten in einem Schritt.
- **Alternativen:**
  - *Immer von selbst fortsetzen:* bequem, verbraucht aber Geld und Kontingent, ohne dass es jemand will.
  - *Alle paar Minuten probieren:* belastet den Anbieter und kann gegen dessen Regeln verstoßen.
  - *Alles dem Gedächtnis des Agenten überlassen:* Es kann fehlen und weiß nicht, was DEVwerft geprüft hat.
- **Folgen und Grenzen:**
  - Die App muss zur vorgemerkten Zeit laufen.
  - Die Meldungen der Agenten sind Text. Ändert ein Anbieter sie, wird die Grenze wieder als
    gewöhnlicher Fehler gezeigt. Außer bei Claude Code sind sie aus Doku und Quellcode übernommen.
  - Die Forschung vor dem Ablauf beginnt nach einer Unterbrechung neu. Wurden mehrere Aufgaben der
    Roadmap auf einmal gestartet, geht nach einem Neustart nur die angefangene weiter.
  - Am Handy gibt es keine Schaltfläche zum Fortsetzen. Eine neue Nachricht von dort macht weiter und
    hebt eine Vormerkung auf, damit dieselbe Arbeit nicht zweimal läuft.
  - Automationen (ADR-0077) werden nicht fortgesetzt. Ein Lauf an der Nutzungsgrenze endet mit einem
    Ergebnis im Posteingang, der nächste kommt erst zum nächsten Termin oder Ereignis.
