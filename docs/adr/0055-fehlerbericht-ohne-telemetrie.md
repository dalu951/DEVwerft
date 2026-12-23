# ADR-0055: Fehlerbericht ohne Telemetrie

- **Status:** angenommen (2026-12-23), ergänzt ADR-0042 und ADR-0046
- **Kontext:** Fehler im Hintergrund gingen auf die Standardausgabe und damit verloren, denn die App
  startet niemand im Terminal. Nach einem Absturz blieb nichts zurück. Ein Sammelserver wie Sentry
  widerspräche dem Grundsatz „keine Telemetrie“.
- **Entscheidung:**
  - **Protokoll im Ordner `diagnose`** des lokalen Datenordners, zwei Dateien zu je höchstens 128 KB.
    Es kommt nicht in die Sicherung der App-Daten.
  - **Bereinigt wird vor dem Schreiben**, nicht erst beim Teilen. Der Anlass ist immer ein fester
    Satz (`&'static str`). Aus Einzelheiten fallen Zitate, Pfade, Adressen, Schlüssel sowie Benutzer-
    und Rechnername weg, im Zweifel zu viel: Vom ersten Pfad an bleibt nur die Fehlernummer. Können
    Worte des Nutzers oder eines Agenten darin stehen, bleibt nur der Anlass (`private_fault`).
  - **Absturzfänger auf zwei Wegen:** Ein Panic-Hook schreibt Meldung und Fundstelle. Für Abstürze in
    Bibliotheken schreibt ein Signal-Handler (Windows: Ausnahmefilter) ein einziges Byte, den Bericht
    daraus macht der nächste Start.
  - **Kein Speicherabbild und kein Stapelverlauf.** Das Abbild könnte Schlüssel und Eingaben
    enthalten. Der Verlauf wäre in Release-Builds leer, weil die Symbole entfernt sind.
  - **Beim nächsten Start** zeigt ein Dialog den Bericht einmal. Er ist bearbeitbar und danach unter
    „Einrichtung“ abrufbar.
  - **Melden** kopiert den Bericht und öffnet das leere Formular auf GitHub. Der Bericht steht nicht
    in der Adresse, sonst bekäme GitHub ihn schon vor dem Absenden.
  - **Fehler der Oberfläche** kommen mit, wenn niemand sie abfängt. Meldungen übernimmt die App nur von
    der Laufzeit selbst, etwa bei `TypeError`.
  - Clippy lehnt `eprintln!` in Kern und Desktop-App ab.
- **Folgen und Grenzen:**
  - Unzitierte Wörter in Fehlermeldungen von Bibliotheken erkennt keine Regel als vertraulich. Deshalb
    sieht der Mensch den Bericht, bevor er ihn teilt.
  - Fehler, die ein Bereich selbst anzeigt, stehen nicht im Protokoll.
  - Stromausfall, `kill -9` und Speichermangel hinterlassen keinen Bericht, und ein Absturz nur der
    Webansicht beendet die App nicht.
  - Der Begleiter fürs Handy hat noch kein Protokoll.
