# ADR-0110: Eine Projektleitung verteilt Arbeit an Pins, die sich nicht in die Quere kommen

- **Status:** angenommen (2026-12-24), baut auf ADR-0019, 0076, 0077, 0095, 0098 und 0102 auf
- **Kontext:** Daniel wünscht sich eine Projektführung wie bei Claude: Man spricht mit einer Leitung, sie gibt
  alle Arbeiten an Pins weiter, die sie selbstständig erledigen, prüfen, nachbessern und übernehmen. Zehn
  Pins sollen auf einmal starten können, ohne dass zwei dieselbe Datei bearbeiten. DEVwerft kann schon
  Arbeitskopien, eigene Prüfungen, Nachbessern und sicheres Übernehmen. Es fehlt, wer aufteilt, wer darüber
  wacht, dass jede Datei nur einem gehört, und wer die Teile ohne Zutun zusammenführt.
- **Entscheidung:**
  - **Neuer Bereich „Projektleitung“** je Projekt, Kernmodul `lead`. Die Leitung ist ein Lauf des gewählten
    Agenten, der im Projektordner nur liest. Sie antwortet mit einem JSON-Objekt: Antwort an den Menschen, neue
    Pins, Nachrichten an Pins, anzuhaltende Pins. Das kann jeder unterstützte Agent. Der Auftrag
    enthält jedes Mal Gespräch und Stand der Pins, deshalb braucht sie keine fortgesetzte Unterhaltung und
    übersteht Neustart und Agentenwechsel.
  - **Jeder Pin besitzt einen Bereich** aus Dateien und Ordnern, den die Leitung festlegt. Ein Pin
    startet nur, wenn sein Bereich sich mit keinem belegten Bereich überschneidet. Das entscheidet
    `Board::startable`, nicht das Modell. Überschneiden sich neue Pins, bekommt die Leitung den Plan einmal
    zurück. Bleibt es dabei, laufen die Pins nacheinander. Ein Pin ohne Bereich besitzt alles und läuft
    allein.
  - **Fremde Dateien sind eine gescheiterte Prüfung.** Vor jeder Prüfung meldet ein Pin an, was er wirklich
    geändert hat. Gehört davon etwas einem anderen, legt DEVwerft es zurück, und der Agent löst seinen Auftrag
    ohne diese Datei. Freie Dateien außerhalb seines Bereichs gehen dabei an ihn über. Das Anmelden geschieht unter der Sperre
    der Ablage, zwei Pins können also nie dieselbe Datei bekommen.
  - **Auch ein fertiger Pin behält seine Dateien,** solange eine Kopie seinen Stand noch nicht enthält. Sonst
    änderte ein anderer sie blind, etwa wenn er nach einem Absturz seinen Auftrag von vorn liest. DEVwerft legt
    solche Änderungen zurück und holt sofort den neuen Stand in die Kopie. Danach darf der Agent darauf
    aufbauen, falls sein Auftrag noch etwas braucht.
  - **Nach einem Absturz** stellt ein Pin zuerst fest, wie viel vom Projekt seine Kopie schon enthält, und
    vergleicht damit. Der vermerkte Stand kann einen Merge zurückliegen, dann gälte die Arbeit anderer als
    seine. Sperrdateien von Git, die länger als fünf Sekunden unberührt sind, räumt DEVwerft in den Kopien weg,
    ebenso `config.lock`. Den Index im Projektordner fasst es nicht an, dort arbeitet auch der Mensch.
  - **Endet die App samt allem, was sie gestartet hat,** trifft es unter Windows oft zuerst die Agenten. Scheitert
    ein Agent wortlos oder ein Pin an Git, wartet DEVwerft deshalb zwei Sekunden, bevor es das festhält
    (`sandbox::outlast`). Endet es selbst in dieser Zeit, gelten die Pins als unterbrochen (ADR-0099).
  - **Ein Bereich bleibt belegt,** bis die Arbeit übernommen oder verworfen ist, auch wenn der Pin hängt.
  - **Ablauf eines Pins:** eigene Arbeitskopie, Einrichtung, Prüfungen vor der Arbeit, Arbeit mit Tests
    zuerst, Prüfungen von DEVwerft, Nachbessern (höchstens dreimal hintereinander), Selbstprüfung, Übernehmen.
    Was schon vorher rot war, hält nicht auf, steht aber im Ergebnis. Das Ergebnis dieser Vorprüfung gilt für
    alle Pins, die vom selben Commit ausgehen.
  - **Übernommen wird der Reihe nach.** Hat sich der Branch bewegt, holt DEVwerft ihn zuerst in die Kopie und
    prüft dort noch einmal. Konflikte und neue rote Prüfungen gehen an den Agenten zurück, der Platz in der
    Reihe wird so lange frei. Danach gilt `Copies::merge` mit allen Schranken aus ADR-0102.
  - **Berechtigungen** legt der Mensch je Projekt fest: was Pins dürfen (Dateien ändern oder auch Befehle
    ausführen), ob sie selbst übernehmen und ob DEVwerft danach zum Git-Dienst überträgt. „Alles erlauben“
    schaltet alles auf einmal ein. Befehle und Übertragen sind anfangs aus. Skills und MCP-Server des Projekts
    stehen den Pins zur Verfügung wie jeder Sitzung.
  - **Nachfassen:** Kommt kein Pin mehr weiter, liest die Leitung die Berichte und darf Folge-Pins
    starten, höchstens dreimal ohne neue Nachricht des Menschen.
  - **Budget und Konten:** Jeder Agentenstart prüft das Budget (ADR-0049). Was auf eine Nachricht des Menschen
    hin startet, zählt als beaufsichtigt, was die Leitung von sich aus nachschiebt, als unbeaufsichtigt
    (ADR-0081).
  - **Neustart:** Laufende Pins gelten danach als angehalten und behalten Kopie und Bereich. Weiter geht es
    auf Klick.
  - **Rechnerlast:** Höchstens zwei Pins prüfen zugleich, die anderen warten. Agenten warten vor allem auf
    ihr Modell, Prüfungen brauchen den Rechner. Arbeitskopien legt DEVwerft je Projekt nacheinander an, weil Git
    seine Konfiguration nur einmal zugleich schreiben lässt.
  - **Nutzungsgrenze oder Budget erreicht:** Dann bleiben auch die wartenden Pins liegen, statt nacheinander
    an derselben Grenze zu scheitern.
  - **Name:** In App, Handbuch und Aufträgen heißen sie Pins (Wunsch von Daniel, 2026-12-27). Im Code heißt der
    Typ weiter `Thread`, weil `Pin` in Rust schon etwas anderes ist (`std::pin::Pin`).
- **Grenzen:**
  - Beim Schreiben hindert nichts einen Agenten, in *seiner* Kopie eine fremde Datei zu ändern. Zugesichert
    ist, dass so etwas nicht übernommen wird.
  - Bearbeitet der Mensch oder eine Sitzung nebenher dieselben Dateien, gibt es wie bisher einen Konflikt.
  - War eine Prüfung schon vorher rot, fällt ein zusätzlicher Fehler in derselben Prüfung nicht auf.
  - Nach einer Nutzungsgrenze geht ein Pin nicht von selbst weiter. *Ersetzt durch
    [ADR-0117](0117-pins-nach-nutzungsgrenze.md).*
  - Das Gespräch gehört nicht zur Sicherung der App-Daten, die Arbeitskopien fehlten dort ohnehin.
  - DEVwerft überschreibt `.git/config` an Ort und Stelle (`git/config.rs`), sonst verliert ein gerade laufender
    abgeschotteter Agent den Schreibschutz darauf (ADR-0043). Ersetzt `git` selbst die Datei, etwa beim Eintragen
    eines Remotes, gilt der Schutz für diesen Lauf nicht mehr. DEVwerft macht die Datei nie kürzer, sonst scheitert,
    wer sie gerade liest. Am Ende können darin leere Zeilen stehen. Wer trotzdem Altes und Neues gemischt
    antrifft, liest beim Öffnen des Projekts gleich noch einmal (`config::patiently`).
  - Endet die App genau beim Anlegen einer Kopie, bleibt eine leere Kopie übrig. Sie steht unter „Parallel“ und
    lässt sich dort verwerfen.
  - Stirbt Git selbst mitten im Übernehmen, liegen dessen Dateien ungesichert im Projektordner. Dann warten die
    Pins, und DEVwerft bietet wie sonst an, sie zu sichern und zu übernehmen.
- **Verworfen:**
  - *Den geführten Ablauf (ADR-0012) je Pin:* Er verlangt scheiternde neue Tests. Doku, Umbauten und
    Aufräumarbeiten könnten Pins dann nicht erledigen.
  - *Sperren auf Dateiebene beim Schreiben:* Agenten schreiben auch über Befehle, und jeder anders.
  - *Einen Pull Request je Pin:* bräuchte einen Git-Dienst. Wer ihn will, schaltet das Übernehmen ab und
    nutzt „Parallel“.
  - *Die Leitung schreiben lassen:* Dann hätte sie Dateien, die sie Pins nicht mehr geben könnte.
