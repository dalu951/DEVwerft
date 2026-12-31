# ADR-0138: Ungewollte Änderungen am Aussehen bemerken

- **Status:** angenommen (2026-12-31), ergänzt ADR-0063 und ADR-0125
- **Kontext:** Der Probelauf nimmt die Startseite am Computer und in Handygröße auf, überschrieb die Bilder aber jedes
  Mal. Wer nur einen Knopf ändern wollte und dabei die Startseite zerstörte, bekam trotzdem „fertig“ gemeldet, solange
  alle Klickwege klappten. Auch eine Aktualisierung in der täglichen Pflege kann das Aussehen verschieben.
- **Optionen:** Bilder Punkt für Punkt vergleichen (meldet jede Uhrzeit und jede Kantenglättung) · den alten Stand
  jedes Mal neu bauen und danebenstellen (dauert Minuten) · ein Modell über die Bilder urteilen lassen (kostet bei
  jeder Prüfung, viele Modelle sehen keine Bilder) · Bilder in groben Feldern vergleichen und ausblenden, was sich von
  selbst ändert
- **Entscheidung:**
  - **Grobe Felder** (`trial::sight`): Verglichen wird die Durchschnittsfarbe je 16 × 16 Pixel. Gemeldet wird ab 15 % der
    gestalteten Fläche; leerer Hintergrund zählt nicht mit. Eine Kleinigkeit bleibt damit still.
  - **Was sich von selbst ändert, zählt nicht:** Zeilen mit Uhrzeit, Datum oder Gruß, laufende Animationen auf ihrem
    ganzen Weg, Videos und eingebettete Seiten. Weicht das Bild ab, wird die Seite ein zweites Mal geöffnet. Was dabei
    schon wieder anders ist, etwa ein zufälliger Spruch, fällt weg.
  - **Vergleichsstand ist der, mit dem das Produkt zuletzt fertig war** (`Report::settled`), nicht der vor der letzten
    Reparatur. Sonst verschwände der Hinweis mit jeder Runde. Seine Bilder liegen als Kopie beim Probelauf.
  - **Ohne neuen Code wird nicht verglichen,** das letzte Ergebnis gilt weiter. So meldet die tägliche Pflege nichts,
    was nur am Datum liegt.
  - **Der Mensch urteilt.** Ob eine Änderung gewollt war, weiß nur er. „Mein Produkt“ zeigt beide Bilder, der Verlauf
    nennt es einmal. Beides hält nichts auf und kostet keinen Agenten.
  - **Nur ein grober Bruch geht in die Reparatur:** Texte, die sichtbar übereinanderliegen und das vorher nicht taten.
    Das wird in der Seite gemessen, nicht am Bild, und gilt für ihre ganze Länge. Fenster, feste Kopfzeilen und
    Unsichtbares zählen nicht. Auch das hält „Fertig“ nicht auf. Eine Nachbesserung an der Bedienbarkeit (ADR-0072), die
    Texte übereinanderlegt, wird verworfen.
- **Grenzen:** Verglichen wird nur die Startseite, und nur, was ohne Scrollen zu sehen ist. Ein Wunsch, der sie ändern
  sollte, wird ebenso gezeigt. Beim ersten Probelauf und direkt nach dem Zurückgehen fehlt der Vergleichsstand. Bei
  Seiten, die fast nur aus Bewegung bestehen, etwa Spielen, bleibt der Vergleich still. Zeitangaben erkennt er auf
  Deutsch und Englisch; ein Kalender, dessen Tage ohne solche Angaben wechseln, kann nach einer Änderung auffallen.
  Mit einem echten Modell ist die Reparatur nicht erprobt.
- **Folgen:** Bestehende Produkte bekommen ihren Vergleichsstand beim nächsten fertigen Probelauf. Wer die Startseite
  neu aufnimmt, geht über `View` und füllt `Shot`.
