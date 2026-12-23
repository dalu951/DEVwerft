# ADR-0050: Zeitlimit und Anhalten für jeden Lauf

- **Status:** angenommen (2026-12-23), ergänzt ADR-0012, ADR-0025, ADR-0039, ADR-0043 und ADR-0045
- **Kontext:** Ein Lauf konnte auf mehreren Wegen für immer hängen. Prüfungen im geführten Ablauf
  und im CI-Wächter hatten kein Zeitlimit und überhörten „Anhalten“. Ein Agent bekam nur eine Bitte
  zu enden; wer sie überging, lief weiter. Nach dem Ergebnis eines Agenten wirkte „Anhalten“ gar
  nicht mehr, ein zurückgelassener Server hielt den Ablauf dann beliebig lange auf. Unter Windows
  endete nur der erste Prozess. Ein Git-Hook lief nach dem Anhalten bis zu 15 Minuten weiter.
- **Entscheidung:**
  - **Der ganze Prozessbaum** gehört zum Lauf (`sandbox/tree.rs`). Prozessgruppen allein genügen
    nicht, denn Agenten starten Befehle in eigenen Gruppen.

    | System | Woran Nachkommen erkannt werden |
    |---|---|
    | Linux | Markierung `DEVWERFT_RUN` in der Umgebung, die jeder Nachkomme erbt |
    | macOS | Verwandtschaft in der Prozessliste |
    | Windows | Job-Objekt, ersatzweise `taskkill /T` |

  - **Erst bitten, dann beenden:** Ein Agent hat 5 Sekunden zum Aufräumen. Prüfungen und Hooks
    enden sofort. Endet ein Lauf von selbst, endet auch, was er zurückgelassen hat. Mit bubblewrap
    war das schon so.
  - **Ein Aufseher je Agent** wartet auf das Ende und hilft nach, auch wenn ein Agent 30 Sekunden
    nach seinem Ergebnis schweigend weiterläuft. Im geführten Ablauf gilt ein Agent nach 60 Minuten
    ohne Lebenszeichen als hängen geblieben.
  - **Beenden der App** beendet alle Agenten, Prüfungen und Hooks (`sandbox::stop_all`). Vorher liefen
    sie unsichtbar weiter, während die App den Ablauf schon als unterbrochen zeigte.
  - **Zeitlimit je Prüfung**, einstellbar von 1 bis 240 Minuten, üblich sind 30
    (`pruefungen.json`). Es gilt für den geführten Ablauf, den CI-Wächter und „Mein Produkt“.
    Ausführer ist überall `PatientRunner`; er setzt `CI=true`, damit Testläufer nicht auf
    Änderungen warten.
  - **Nicht fertig ist ein eigenes Ergebnis** (`timed-out`). Es gilt als rot und geht mit der
    Ausgabe an den Agenten. Als Beweis, dass neue Tests scheitern, zählt es nicht.
  - **Hooks und Push** eines Ablaufs enden beim Anhalten (`Repo::stoppable`). Lokale Schritte von Git
    laufen zu Ende, damit keine Sperrdateien zurückbleiben.
  - **Was nach dem Anhalten scheitert**, heißt „angehalten“ und nicht „fehlgeschlagen“.
- **Folgen und Grenzen:**
  - Ein Server, den ein Agent im Hintergrund startet, überlebt die Sitzung nicht. Dafür gibt es das
    Terminal.
  - Stürzt die App ab, laufen Agenten unter Linux und macOS weiter. Der Browser für Probelauf und
    Vorschau endet auch dann, eine kleine Wache beendet ihn.
  - macOS: Wer sich absetzt und dessen Starter schon vor dem Anhalten beendet war, wird nicht
    erkannt. Die Tests zum Anhalten laufen seit ADR-0056 auch auf einem Mac.
  - Windows kennt keine Bitte zum Aufräumen, Agenten enden dort sofort.
  - Die Einrichtung eines Agenten vor dem ersten Schritt lässt sich nicht unterbrechen.
  - Commits im Bereich „Git“ haben keinen Knopf zum Anhalten. Für ihre Hooks bleibt es bei
    15 Minuten.
