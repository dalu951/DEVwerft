# ADR-0126: Neue Produkte vom Handy beginnen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0078 und ADR-0039
- **Kontext:** Ideen kommen unterwegs. Vom Handy ließ sich ein Produkt bisher nur weiterführen, nicht
  beginnen: Ordner, Agent und Zustimmungen gab es nur am Rechner. Eine Verbindung unterwegs reißt ab, und
  eine verlorene Antwort darf kein zweites Projekt hinterlassen.
- **Entscheidung:**
  - **Eigene Fähigkeit `begin`:** `Ask::Begin` und `Ask::BeginPhoto`, dazu ein Schalter am Rechner, aus nach
    jedem Update. Er wirkt nur mit Fernsteuerung, „Mein Produkt“ und Antworten vom Handy. Ältere Rechner
    nennen die Fähigkeit nicht, dann zeigt das Handy den Weg gar nicht und schickt nichts.
  - **Nur das Bild:** Der Rechner legt das Projekt an und malt das Bild vom Produkt. Dann wartet es wie jedes
    andere. Gebaut wird erst nach der Bestätigung, am Handy oder am Rechner.
  - **Eine Kennung je Idee (`journey::Outset`):** Das Handy würfelt sie einmal und schickt sie bei jedem
    Versuch mit. Der Rechner merkt sich in `vom-handy.json`, welcher Ordner und welches Projekt dazu gehören,
    und zwar bevor er etwas anlegt. Ein zweiter Versuch findet das Vorhandene, auch nach einem Absturz
    mittendrin.
  - **Ablehnung oder Funkloch (`Refused`):** Hat der Rechner geantwortet, dass es nicht geht, lässt sich die
    Idee ändern. Bei jedem anderen Fehler ist offen, was ankam. Dann bleibt der Text fest, und nach dem
    Verbinden geht dieselbe Idee einmal von selbst noch einmal los.
  - **Fotos erst auf Nachfrage:** Bis zu drei. Die Idee nennt nur ihre Kennungen, der Rechner sagt, welche ihm
    fehlen, und das Handy schickt sie in Stücken. Vorher zeichnet es sie neu, höchstens 1600 Pixel. Damit
    fallen auch Standort und Kameradaten weg. Der Rechner prüft Größe und Art und legt sie als Anhänge ab
    (ADR-0065).
  - **Pfade bleiben am Rechner:** Das Handy nennt nur einen Namen. Den Ordner wählt der Mensch am Rechner. Ist
    der Name vergeben, hängt der Rechner eine Zahl an und überschreibt nichts.
  - **Agent wie zuletzt:** Es baut der Agent des letzten Produkts, sonst der erste angemeldete. Die Zustimmung
    zu Prüfungen im Hintergrund gilt weiter wie beim letzten Produkt. Volles Vertrauen gibt es vom Handy aus nie.
  - **Sprechen über die Tastatur:** iOS und Android bringen das Diktieren mit. Die App braucht kein Mikrofon.
- **Verworfen:**
  - *Doppelte am Namen oder Text erkennen:* Zwei gleiche Ideen können gewollt sein, und wer nach einem
    Funkloch ein Wort ändert, bekäme doch zwei.
  - *Alles in einer Nachricht:* Drei Fotos sprengen die Grenze der Nachrichten, und nach jedem Abbruch finge
    es von vorn an.
  - *Agent und Ordner am Handy wählen:* mehr Fragen, und das Handy sähe Pfade.
  - *Offline sammeln:* Mehrere Ideen in einer Warteschlange wären mehr, als der Weg heute braucht.
- **Grenzen:** Der Rechner muss an sein. Das Handy merkt sich eine Idee, deren Fotos nur, solange die App
  läuft. Der Rechner kennt die letzten hundert Ideen. Eine gelöschte entsteht nicht neu, sondern meldet, dass es
  sie nicht mehr gibt. Design und Bausteine wählt man danach am Rechner. Auf echten Telefonen ist die Kamera
  nicht geprüft.
- **Folgen:** Android braucht die Angabe `queries` für die Kamera-App, sonst öffnet sich nur die Bildauswahl.
  Neue Wege zu einem Projekt ohne Mensch am Rechner nehmen `Registry::include`, damit das offene Projekt offen
  bleibt.
