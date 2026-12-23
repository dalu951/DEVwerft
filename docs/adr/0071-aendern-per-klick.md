# ADR-0071: Produkte per Klick in der Vorschau ändern

- **Status:** angenommen (2026-12-23), ergänzt ADR-0039, ADR-0041, ADR-0063 und ADR-0065
- **Kontext:** Wer keinen Code liest, kann eine Stelle zeigen, sie aber oft nicht so beschreiben, dass
  ein Agent sie sicher findet. Kleine Änderungen wie ein anderes Wort oder eine andere Farbe kosteten
  einen ganzen Agentenlauf.
- **Entscheidung (`devwerft_core::preview`):**
  - **Ein Bild zum Anklicken:** Die Vorschau nutzt Bühne und Browser des Probelaufs (ADR-0063). Die App
    zeigt ein Bild der Seite und legt über jedes sichtbare Element eine Schaltfläche. So funktioniert
    sie bei jedem Produkt mit Seite gleich, ohne dessen Code zu ändern, mit Maus und Tastatur. Unter
    „Benutzen“ gehen Klicks, Tasten und Blättern an die echte Seite, damit auch Unterseiten und
    Dialoge erreichbar sind.
  - **Wie der Probelauf abgeschottet:** Wegwerfprofil, Kopie des Projekts, keine echten Einträge. Nach
    15 Minuten ohne Eingabe endet die Vorschau von selbst.
  - **Stufe 1, Wünsche anheften:** Jeder Wunsch merkt sich Bild mit nummeriertem Rahmen, Adresse,
    Selektor, HTML, Design-Variablen und die wahrscheinlichen Zeilen im Quelltext. Alle zusammen gehen
    als ein Wunsch in „Mein Produkt“ und werden **ohne Planungslauf** zu genau einer Aufgabe. Der
    Auftrag erlaubt nur die markierten Stellen. Was die Seite zeigt, gilt als fremder Text (ADR-0046).
  - **Stufe 2, Texte direkt:** DEVwerft ersetzt einen Text nur selbst, wenn seine Stelle eindeutig ist.
    Steht er mehrfach im Quelltext oder kommt er in Tests in anderer Form vor, bleibt der Weg über den
    Wunsch. Erwartet ein Test genau diesen Text, ändert er sich mit, ebenso gespeicherte Klickwege.
  - **Stufe 2, Aussehen direkt:** Farbe, Ecken und Schrift lassen sich ändern, wenn das Element dafür
    eine Variable aus `design/` nutzt. Die Änderung landet in `design.json` (ADR-0041), gilt also
    überall, wo die Variable steht; die Oberfläche sagt das. Vor dem Speichern ist sie in der Vorschau
    zu sehen.
  - **Kein Agent, kein Budget:** Stufe 2 ist je ein eigener Commit und ein gesicherter Stand. Sie
    wartet, solange im Projekt gearbeitet wird.
- **Verworfen:**
  - *Seite im Rahmen (iframe) und ein Skript einschleusen:* braucht einen Zwischenserver, der HTML,
    WebSockets und Sicherheitsregeln des Produkts umschreibt, und liefert unter Linux und macOS kein
    Bild für den Agenten.
  - *Fundstellen über Erweiterungen je Framework:* DEVwerft baut beliebige Software. Angaben, die
    Svelte und React im Entwicklungsmodus mitliefern, werden genutzt, aber nicht vorausgesetzt.
  - *Bei mehreren Fundstellen die wahrscheinlichste nehmen:* Eine still falsch geänderte Stelle fällt
    jemandem, der keinen Code liest, erst spät auf.
- **Grenzen:** Nur Produkte mit Seite und nur in „Mein Produkt“. Zusammengesetzte Texte („3 offen“) und
  fest eingetragene Farben gehen nur als Wunsch. Inhalte fremder Rahmen sind nicht wählbar. Muss ein
  Produkt erst gebaut werden, ist ein neuer Text erst danach zu sehen; die Oberfläche sagt das.
- **Folgen:** Wünsche in „Mein Produkt“ können Angaben für den Agenten enthalten
  (`preview::split`), die weder Verlauf noch Oberfläche zeigen.
