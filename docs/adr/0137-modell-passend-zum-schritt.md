# ADR-0137: Einfache Schritte darf ein kleineres Modell bauen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0079, ADR-0111 und ADR-0112
- **Kontext:** „Mein Produkt“ macht jeden Schritt mit demselben Modell, vom Planen bis zum Umbenennen eines Knopfs. Wofür
  Geld und Kontingent draufgehen, sah niemand: Der Verbrauch stand nur je Lauf da.
- **Optionen:** weniger Aufwand beim selben Modell (`--effort`: Claude Code und Codex arbeiten schon mit mittlerem oder
  niedrigem) · das Modell mitten in der Unterhaltung wechseln (der Anbieter liest sie dann ganz neu und berechnet das) ·
  ganze Aufgaben ans kleinere Modell (dann plant und prüft es sich selbst) · zwei Unterhaltungen je Aufgabe
- **Entscheidung:**
  - **Erst messen.** Jeder Auftrag im Ablauf zählt für seinen Schritt (`Meter::add_for`). „Wofür bisher“ zeigt Anteile je
    Schritt und Modell, auch ohne die Wahl unten.
  - **Zwei Einstellungen** (`Journey.thrift`): „Gründlich“ ist voreingestellt und lässt alles wie bisher. „Ausgewogen“
    gibt Einfaches ab. Voreingestellt wird es erst, wenn echte Läufe zeigen, dass es lohnt.
  - **Einfach ist, was der Plan so nennt und was nicht heikel klingt** (`thrift::simple`). Bei Anmeldung, Rechten,
    Geheimnissen, Zahlungen und Umstellungen von Daten gilt das Urteil des Plans nicht.
  - **Zwei Modelle je Aufgabe** (`Tandem`): Das starke plant, sieht durch und prüft. Das kleinere schreibt Tests und Code in
    seiner eigenen Unterhaltung und bekommt den Plan mit. Produktbild, Endkontrolle, Reparatur, Feinschliff und
    Sicherheitslücken bleiben beim starken.
  - **Ein Fehlschlag genügt.** Schlägt eine Prüfung fehl oder verlangt die Durchsicht etwas, macht das starke den Rest der
    Aufgabe. Dasselbe gilt, wenn das kleinere gar nicht arbeiten kann. Eine Aufgabe, die schon einmal scheiterte, bekommt
    es nicht mehr. Abbruch und Budget sind kein Fehlschlag.
  - **Welches kleinere:** Bei Claude Code „sonnet“, wenn sich das starke als Opus oder Fable meldet. Codex nennt sein
    Modell nicht, deshalb gilt `codex debug models`: das neueste Modell der Reihe „Sol“, wenn darüber ein anderes steht.
    Ist nichts sicher zu sagen, bleibt es beim starken.
  - **Eine eigene Wahl gilt.** Ein Profil in DEVwerft, ein Modell in den Einstellungen des Agenten, eine eigene Adresse oder
    ein Cloud-Zugang (`logins::own_model`): Dann macht dieses Modell alles, und die Oberfläche sagt es.
  - **Die Schätzung verspricht nichts.** Ohne eigenes „ausgewogen“ gebautes Produkt bleibt die Mitte gleich, nur die Spanne
    wird weiter. Danach lernt sie getrennt. Wer mitten im Bau umstellt, liefert für keine der beiden einen vollen Vergleich.
- **Grenzen:**
  - Geprüft mit nachgebauten Agenten. Ob und wie viel „Ausgewogen“ spart, ist nicht gemessen. Übergabe und Nachbessern
    kosten selbst etwas.
  - Der Plan entscheidet über „einfach“. Nennt er nichts so, ändert sich nichts.
  - Nur Claude Code und Codex, nur „Mein Produkt“.
  - Vorgaben einer Firma für Claude Code (verwaltete Einstellungen) liest DEVwerft nicht. Scheitert
    „sonnet“ daran, übernimmt das starke Modell.
  - Heikles erkennt eine Wortliste auf Deutsch und Englisch.
- **Folgen:** Wer in einem Ablauf Verbrauch zählt, nimmt `Meter::add_for`, sonst fehlt er in „Wofür bisher“. Ein Agent mit
  mehreren Unterhaltungen muss sie alle in `Memory` ablegen, sonst beginnt eine nach einer Pause von vorn.
