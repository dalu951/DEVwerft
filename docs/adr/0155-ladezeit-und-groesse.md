# ADR-0155: Ladezeit und Größe der Startseite messen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0063 und ADR-0138
- **Kontext:** Der Probelauf wartete auf die Seite, maß aber nicht, wie viel sie lädt. Ein Foto mit 8 MB aus der Kamera
  fiel am eigenen Rechner nicht auf, auf einem Handy mit langsamem Netz lud es 40 Sekunden.
- **Optionen:** Lighthouse mitliefern (groß, viele Kennzahlen, die niemand hier braucht) · nach der Ladezeit urteilen
  (schwankt mit dem Rechner) · Größe messen und danach urteilen, Zeit nur zeigen
- **Entscheidung:**
  - **Gemessen wird am Handy** (`trial::weigh`): alles, was die Startseite ohne Zutun holt, so wie es über die Leitung
    geht. Danach öffnet sie sich noch einmal mit 1,6 Mbit/s und 150 ms Verzögerung. Reicht die Leitung ohnehin nicht
    für 20 Sekunden, entfällt dieser zweite Besuch.
  - **Geurteilt wird nur nach der Größe.** Zu viel ist mindestens 1 MB und mindestens die Hälfte mehr als beim letzten
    guten Stand (`Report::weighed`). Was zu schwer war und blieb, wird nie zum Maßstab.
  - **Beim ersten Bauen** fehlt ein Vorher. Dort zählt nur ein einzelnes eigenes Bild ab 1 MB. Übernommene Produkte und
    solche aus der Zeit vor dieser Messung bekommen zuerst nur einen Maßstab.
  - **Ohne neuen Code kein neues Urteil:** Dann liegt es an den Einträgen und nicht am Produkt.
  - **DEVwerft legt die kleinere Fassung bereit.** Ein Agent hat oft kein Programm, das Bilder verkleinert. Der Browser
    des Probelaufs kann es: höchstens 1600 Pixel Kantenlänge, JPEG bleibt JPEG, PNG und WebP werden WebP. Der Auftrag
    nennt die Datei, der Agent tauscht sie aus. Bewegte Bilder bleiben, wie sie sind.
  - **Es hält „Fertig“ nicht auf.** Wie bei anderen Mängeln folgen bis zu drei Reparaturen, danach steht es offen da.
- **Grenzen:** Nur die Startseite, und nur, was sie ohne Scrollen holt. Filme zählen erst, wenn sie ganz geladen sind. Ein
  Webserver im Netz packt Texte oft kleiner als der Probelauf, dort lädt die Seite dann etwas schneller. Die Rechenzeit
  eines alten Handys ist nicht nachgestellt. In den Code eingebettete Bilder zählen mit, bekommen aber keine kleinere
  Fassung. Die Originale bleiben in der Vergangenheit von Git. Mit einem echten Modell ist die Reparatur nicht erprobt.
- **Folgen:** Jeder Probelauf dauert einige Sekunden länger. Bestehende Produkte bekommen ihren Maßstab beim nächsten.
