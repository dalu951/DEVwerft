# ADR-0130: Stände benennen und samt Daten festhalten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0069
- **Kontext:** Ein gesicherter Stand hatte nur Commit, Text und Zeit. „Der Stand vor dem Sommerfest“ war
  in der Liste kaum zu finden und fiel nach 50 weiteren Ständen weg. Die Datenkopie dazu verschwand noch
  früher, denn der Tresor behält je Projekt nur 30.
- **Entscheidung:**
  - **Name und Stern am Stand:** `Savepoint` bekommt `name`, `starred` und `copy`, alle freiwillig. Alte
    Dateien öffnen sich unverändert. Die Grenze von 50 zählt nur Stände ohne Stern. Wer in der Oberfläche
    einen Namen vergibt, merkt den Stand damit auch.
  - **Die Datenkopie gehört zum Stand (`journey::remember`):** Beim jetzigen Stand entsteht sie sofort. Bei
    einem früheren ist es die letzte passende, bevor der nächste Stand kam. `Vault::hold` nennt immer alle
    festzuhaltenden Kopien auf einmal, so bleibt keine versehentlich für immer liegen. Festgehaltene zählen
    nicht zu den 30 Kopien und 2 GB. Beim Zurückgehen stehen sie immer zur Wahl. Der Vorschlag folgt
    weiter ADR-0069: Passen die jetzigen Daten, bleiben sie.
  - **Merken geht, während gebaut wird:** Der laufende Weg hat seinen eigenen Stand im Speicher.
    `JourneyStore::sync` übernimmt Namen und Sterne aus der Datei und holt Gemerktes zurück, das der Weg
    schon fallen ließ.
  - **Startbilder aus dem Probelauf (`vault::Album`):** Die Endkontrolle führt genau den jetzigen Stand vor.
    Ihr Bild der Startseite kommt verkleinert neben die Datenkopien, je Commit eines.
  - **Veröffentlichtes wird abgeleitet, nicht gespeichert:** Maßgeblich bleibt die Liste der Fassungen aus
    ADR-0044. Liegen zwischen Stand und veröffentlichtem Commit noch kleine Commits, zählt der nächste
    Stand davor.
- **Verworfen:**
  - *Git-Tags:* Sie gerieten beim Pushen ins Netz, und die Datenkopie bräuchte trotzdem einen eigenen Ort.
  - *Nach jedem Schritt einen Browser starten:* Jeder Schritt dauerte länger, nur für ein Bild.
  - *Veröffentlichte Stände von selbst festhalten:* Mit jeder Fassung wüchse der Platzbedarf, ohne dass
    jemand darum gebeten hat.
- **Grenzen:** Ein Bild haben nur Stände, die im Browser vorgeführt wurden. Pakete für den eigenen Server
  sind nicht gekennzeichnet, denn DEVwerft erfährt nicht, ob sie online gingen. Festgehaltene Kopien haben
  keine Obergrenze. Endet die Begleitung, gelten auch für sie wieder die üblichen Regeln.
