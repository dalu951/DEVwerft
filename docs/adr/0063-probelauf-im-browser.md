# ADR-0063: Fertige Produkte im echten Browser vorführen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0039
- **Kontext:** Die Endkontrolle von „Mein Produkt“ führte Bau- und Testbefehle aus und öffnete das
  Produkt nie. Eine Seite, die baut und leer bleibt, galt als fertig. Wer keinen Code liest, kann
  das Ergebnis aber nur am Produkt selbst beurteilen.
- **Entscheidung (`devwerft_core::trial`):**
  - **Vorhandener Browser zuerst:** Gesteuert wird ein installierter Browser auf Chromium-Basis
    (Chrome, Chromium, Edge, Brave, Vivaldi). Er hält sich selbst aktuell, und Edge gehört zu
    Windows. Fehlt einer, lädt DEVwerft auf Klick „Chrome for Testing“ ohne Fenster nach (rund
    130 MB), nur von Googles Ablage und nur in den Datenordner der App. Nie von selbst.
  - **Eigene kleine Fernsteuerung:** Gebraucht werden rund 20 Befehle des Chrome DevTools
    Protocol über `tungstenite`. `headless_chrome` und `chromiumoxide` brächten das ganze
    Protokoll und eine eigene Prozessverwaltung mit, die Anhalten (ADR-0050) umgeht.
  - **Wegwerfprofil:** Jeder Lauf bekommt ein leeres Profil, jeder Klickweg darin einen neuen
    Besucher. Anmeldungen und Daten des Nutzers sind nicht erreichbar. Der Browser behält seine
    eigene Abschottung, sie wird nie abgeschaltet.
  - **Echte Daten bleiben unberührt:** Der Startbefehl des Produkts läuft in der Sandbox
    (ADR-0043) in einer Kopie ohne ignorierte Dateien, also ohne Datenbank und ohne `.env`.
  - **Der Startbefehl geht vor:** Nur ohne ihn liefert DEVwerft eine fertige Seite selbst aus. In
    einem echten Lauf waren alle Tests grün, aber der eigene Startserver gab Module mit falschem
    Dateityp aus, und kein Knopf tat etwas. Ein eigener Server von DEVwerft hätte das verdeckt.
  - **Der Agent schlägt vor, DEVwerft urteilt:** Der Agent kennt den Code und nennt je Funktion die
    Klicks und den Text, an dem man den Erfolg erkennt. Ausführen und beurteilen geschieht ohne
    Modell. Was schon vor dem ersten Klick zu sehen war, gilt nicht als Beweis.
  - **Einmal gefragt, oft benutzt:** Klickwege stehen im Stand des Wegs und laufen bei jeder Pflege
    ohne Modellkosten. Gefragt wird nur, wenn sich das Produkt geändert hat und ein Weg fehlt oder
    scheitert, und dann höchstens einmal je Endkontrolle.
  - **Was aufhält:** Produkt startet nicht, Seite lädt nicht, Seite bleibt leer. Leer heißt: kein
    Text und kein Bedienelement, oder das Bild hat nur eine Farbe. Alles andere (Fehlermeldungen,
    fehlende Dateien, zu breit fürs Handy, gescheiterte Funktion) geht dreimal in die Reparatur und
    wird danach offen genannt. Auch ein Klickweg kann irren und soll nichts endlos aufhalten.
  - **Bilder am Projekt:** Startseite in Computer- und Handybreite, je Funktion vorher und nachher,
    dazu `ergebnis.json`, alles in `.devwerft/probelauf`. Der Ordner schließt sich selbst aus Git aus.
- **Verworfen:**
  - *Das Fenster von Tauri nutzen:* auf jedem System eine andere Schnittstelle für Bilder und
    Eingaben, und fremder Code liefe im Prozess der App.
  - *WebDriver:* braucht zu jedem Browser ein passendes zweites Programm.
  - *Playwright mitliefern:* setzt Node.js voraus und lädt eigene Browser. Produkte ohne Node.js
    gingen leer aus.
  - *Den Agenten selbst klicken lassen:* teuer bei jedem Lauf, und er würde sein eigenes Werk
    beurteilen.
  - *Browser ungefragt laden:* rund 130 MB von einem Dritten brauchen ein Ja.
- **Grenzen:** Ohne Browser wird ein Produkt weiterhin fertig, die Oberfläche sagt dann, dass es
  niemand angesehen hat. Firefox und Safari lassen sich nicht nutzen. Neue Fenster, Downloads,
  Dateiauswahl und Inhalte in eingebetteten Rahmen sind nicht vorführbar. Der nachgeladene Browser
  aktualisiert sich nicht selbst. Unter Ubuntu ab 23.10 kann er an den Regeln für Programme ohne
  eigenes AppArmor-Profil scheitern; ein installierter Browser funktioniert dort. Programme ohne
  Webseite prüft weiterhin nur der Test.
- **Folgen:** Bestehende Produkte führt die nächste Pflege vor. Das kostet einmalig eine Frage an
  das Modell. Neue Startvorlagen mit Server müssen ohne `.env` mit leerer Datenbank starten, ihre
  Adresse ausgeben und `PORT` beachten.
