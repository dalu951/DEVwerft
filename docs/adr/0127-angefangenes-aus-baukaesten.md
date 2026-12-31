# ADR-0127: Angefangenes aus Baukästen übernehmen: eigene Kopie, erst prüfen, dann weiterbauen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0051 und ADR-0063
- **Kontext:** Viele fangen bei Lovable, Bolt, Base44 oder Firebase Studio an und kommen dort nicht weiter. Firebase
  Studio endet am 22. März 2027. „Mein Produkt“ kannte nur neue Ideen: Wer ein fertiges Projekt öffnete, bekam einen Plan,
  der mit einem Grundgerüst beginnt. Beim Umzug kommt nur der Code mit. Einträge, Anmeldung und Schlüssel bleiben beim
  Anbieter, und das sagt einem niemand.
- **Optionen:** das Projekt am alten Ort weiterbearbeiten (Lovable gleicht jeden Push mit dem laufenden Produkt ab) ·
  den fremden Dienst gleich mit umziehen (braucht Zugang zu echten Daten und scheitert je Dienst anders) · nur eine
  Anleitung schreiben (lässt Einsteiger allein) · eine eigene Kopie, eine ehrliche Auskunft und dann derselbe Weg
- **Entscheidung:**
  - **Immer eine Kopie** (`devwerft_core::takeover`). Ordner, ZIP oder Git-Adresse werden nur gelesen. `.git` aus Ordnern
    und ZIP-Dateien bleibt zurück, denn Hooks und Einstellungen darin sind Code. Ein Klon behält den Verlauf, verliert
    aber jede Adresse des Originals. Zurückgeschrieben werden kann also nichts.
  - **ZIP-Dateien sind fremd.** Führt ein einziger Name aus dem Ordner heraus, auch nur nach den Regeln von Windows, wird
    nichts übernommen. Verknüpfungen entstehen nie. Größe und Zahl werden beim Auspacken gezählt, nicht dem Archiv
    geglaubt. Gefüllt wird ein Ordner daneben, der erst am Ende an seinen Platz kommt.
  - **Auskunft ohne Agent und ohne Start** (`takeover::survey`): Baukasten an seinen Spuren, fremde Dienste an den
    Paketen, fehlende Angaben an `process.env` und `import.meta.env` ohne Wert. Unbekanntes heißt „Woanders begonnen“ und
    geht denselben Weg.
  - **Das Produktbild beschreibt, was da ist.** Es fragt nichts und plant nichts. Danach kommt die Endkontrolle, nicht der
    Plan. Erst wenn der mitgebrachte Stand sie einmal bestanden hat, wird der erste Wunsch gebaut (`Journey::arriving`).
    Sonst wüsste niemand, ob eine Änderung etwas zerbrochen hat oder es vorher schon kaputt war.
  - **Rahmen und Dienste bleiben.** Aufträge an den Agenten sagen: nichts umschreiben, keine Tests gegen echte Dienste,
    fehlt ein Testlauf, ist er die erste Aufgabe.
  - **Einstellungen aus `.env` bleiben auf dem Rechner** und kommen in keinen Commit, auch wenn der Baukasten sie
    mitgesichert hatte. Vorschau und Probelauf bekommen sie bei Übernommenem mit, sonst bliebe die Seite leer. Dafür geht
    der Probelauf dort keine Klickwege, sobald echte Einträge oder eigene Zugangsdaten im Spiel sind.
  - **Fehlende Angaben sind kein Fehler des Produkts.** Bleibt die Seite deshalb leer, steht das da, und kein Agent
    versucht es zu reparieren.
  - **Schlüssel im Quelltext halten auf,** mit Dateinamen. Ausgenommen ist die Web-Angabe von Firebase: Sie steht in jeder
    ausgelieferten Seite. Die Kopie kennzeichnet die Zeile.
  - **npm für alle.** Lovable legt eine Sperrdatei für Bun bei. Die Kopie lässt sie weg, damit niemand Bun braucht.
  - **Freigabe wie bei jedem fremden Projekt** (ADR-0051). Bringt es Hooks oder MCP-Server mit, wartet der erste
    Agentenstart auf den Menschen.
- **Grenzen:** Geprüft mit nachgebauten Beispielen, nicht mit echten Downloads der vier Anbieter, und mit einem
  nachgebauten Agenten. Einträge ziehen nicht um. Fehlende Angaben trägt man von Hand in `.env.local` ein. Beim ersten
  Prüfen kann der Agent mehrere Anläufe brauchen, wenn der Baukasten Lint-Fehler hinterließ. Der gelöschte Bun-Stand
  bedeutet, dass npm die Versionen neu wählt. Dauer und Kosten schätzt DEVwerft für Übernommenes nicht. Bei Klonen kann
  ein Schlüssel im alten Verlauf stehen bleiben, die Endkontrolle meldet nur den heutigen Stand. Auf Rechnern ohne
  IPv6 startet „Ansehen“ nicht, wenn das Projekt fest auf `::` lauscht (Lovable), nur der Probelauf umgeht das.
- **Folgen:** Ein neuer Baukasten ist eine Variante in `Builder` mit seinen Spuren, ein neuer Dienst eine in `Tie` samt
  Text. Wer den Weg eines Produkts ändert, bedenkt `Journey::taken`.
- **Quellen:** [Firebase Studio umziehen](https://firebase.google.com/docs/studio/migrating-project) ·
  [Lovable selbst betreiben](https://docs.lovable.dev/tips-tricks/self-hosting) ·
  [Bolt: Dateien](https://support.bolt.new/building/using-bolt/projects-files) ·
  [Base44: Aufbau](https://docs.base44.com/developers/app-code/overview/project-structure)
