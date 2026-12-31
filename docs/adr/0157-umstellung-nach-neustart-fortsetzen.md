# ADR-0157: Umstellungen nach einem Neustart fortsetzen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0079, ADR-0091 und ADR-0141
- **Kontext:** Eine Umstellung auf eine neue Hauptversion dauert oft Stunden. Nach Stromausfall, Neustart oder
  Nutzungsgrenze blieb nur die Arbeitskopie. Weiter ging es bei der ersten Prüfung, mit neuem Plan und neuen
  Kosten, in der Repo-Pflege ebenso wie beim Umbau in „Mein Produkt“.
- **Entscheidung:**
  - **Zwischenstand nach jedem fertigen Abschnitt:** Prüfung davor, Plan, angehobene Version, jeder Schritt des
    Plans, jede Nachbesserung und der letzte Blick. `upgrade::Checkpoint` hält Commit, Hauptstand, Plan und Ergebnisse
    fest. Er liegt im Datenordner unter `fortsetzen/`, den Agenten nicht erreichen: Sonst könnten sie einen Schritt
    für fertig erklären.
  - **Der angefangene Schritt beginnt neu.** Die Kopie geht auf den Commit des Zwischenstands zurück, Halbfertiges
    wird verworfen. Commits, die danach in der Kopie entstanden sind, bleiben. Der Agent beginnt eine neue
    Unterhaltung und bekommt Plan und Erledigtes mit. Die alte Unterhaltung kennt den verworfenen Stand und
    würde darauf aufbauen.
  - **Erst abgleichen:** Hat sich der Hauptstand geändert und steht erst der Plan, beginnt die Umstellung auf dem
    neuen Stand. Ist die Version schon angehoben, laufen die Prüfungen auf dem neuen Hauptstand, dann wird er
    eingearbeitet, und Nachbessern und letzter Blick beginnen neu. Die Sperrdatei wird neu berechnet statt
    zusammengeführt. Bei anderen Konflikten oder umgeschriebenem Verlauf beginnt die Umstellung von vorn und
    sagt das.
  - **Fortsetzbar ist, was unterbrochen wurde:** Anhalten, Nutzungsgrenze, Netz, abgebrochener Agent, Neustart. Ein
    Ergebnis wie „Prüfungen bleiben rot“ ist kein Abbruch, dafür gibt es nur den neuen Anlauf.
  - **Repo-Pflege nur auf Klick:** „Wartet auf dich“ meldet die Unterbrechung, „Jetzt fortsetzen“ fragt wie der Start
    nach Freigabe und Budget. **„Mein Produkt“** geht wie bisher von selbst weiter (ADR-0039). Als gescheitert gilt der
    Umbau erst, wenn drei Anläufe hintereinander nichts fertig bringen.
  - **Neue Pakete** misst DEVwerft auch nach dem Fortsetzen am Hauptstand (ADR-0052). Ein Paket, das der Agent vor dem
    Abbruch ergänzt hat, gilt also nicht als schon vorhanden.
  - **Verwerfen** löscht Kopie, Branch und Zwischenstand.
- **Verworfen:**
  - *Zusammenführen vor jedem Fortsetzen ohne eigene Prüfung des Hauptstands:* Rote Prüfungen aus dem Hauptstand
    sähen aus wie Fehler der Umstellung, und der Agent besserte am falschen Ort nach.
  - *Angefangene Dateien behalten wie im geführten Ablauf (ADR-0079):* Bei einem Stromausfall mitten im Schreiben
    sind sie womöglich unvollständig, und Schritte einer Umstellung sind klein.
- **Folgen:**
  - Eigene Änderungen in der Arbeitskopie, die nicht in einem Commit stehen, gehen beim Fortsetzen verloren. Das
    steht neben der Schaltfläche.
  - Umstellungen, die vor dieser Fassung unterbrochen wurden, haben keinen Zwischenstand und beginnen neu.
  - Am Handy lässt sich eine Umstellung nicht fortsetzen.
  - Stürzt nur die App ab und nicht der Rechner, läuft der Agent unter Linux und macOS noch zu Ende (ADR-0050). Schreibt er
    dabei nach dem Fortsetzen in die Kopie, landet das im nächsten Schritt. Prüfungen und letzter Blick sehen es.
- **Geprüft** in der gebauten App unter Linux mit echtem npm und nachgebautem Agenten: App mitten im zweiten Schritt
  hart beendet, ein Commit auf dem Hauptbranch, neu gestartet, fortgesetzt, verworfen. Mit echtem Modell, unter Windows
  und macOS nicht von Hand geprüft.
