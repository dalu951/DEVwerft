# ADR-0147: Ein Wochenüberblick über alle Projekte

- **Status:** angenommen (2026-12-31), ergänzt ADR-0062, ADR-0018 und ADR-0049
- **Kontext:** „Wartet auf dich“ zeigt nur Offenes. Was in der Woche lief und was es gekostet hat, stand verstreut in
  jedem Projekt für sich. Wer mehrere Projekte hat und Agenten auch ohne Aufsicht arbeiten lässt, verliert den Überblick.
- **Optionen:** einen Agenten zusammenfassen lassen (kostet jede Woche und kann Falsches behaupten) · ein eigener Bereich
  (die Seitenleiste wurde gerade erst kürzer, ADR-0115) · ein Eintrag wie jeder andere im Posteingang (löst Mitteilungen
  und den Hinweis aufs Handy aus, obwohl nichts wartet) · eine Karte über den Einträgen
- **Entscheidung:**
  - **`inbox::week` zählt, was die Bereiche ohnehin festhalten:** Verbrauch, Verlauf, „Mein Produkt“, Veröffentlichungen,
    Projektleitung, Automationen und Autopilot. Der Kern liefert nur Zahlen, die Sätze stehen in `src/lib/week.ts`.
  - **Eine Karte in „Wartet auf dich“.** Sie zählt nicht zur Zahl in der Seitenleiste und löst keine Mitteilung aus.
    „Gelesen“ blendet sie bis zum nächsten Montag aus, unter „Mitteilungen“ lässt sie sich abschalten. Dann wird auch
    nichts gezählt.
  - **Die Woche geht von Montag bis Sonntag nach der Uhr des Rechners.** Erkannt wird sie am Datum des Montags, damit
    eine Reise in eine andere Zeitzone sie nicht noch einmal zeigt.
  - **Einmal gebaut, bleibt der Überblick die Woche über gleich** (`inbox.json`). Manche Bereiche heben nur die letzten
    Läufe auf. Später nachgezählt, würden die Zahlen von Tag zu Tag kleiner. Fehlt schon beim Bauen etwas, steht
    „mindestens“ davor.
  - **Was nicht lesbar ist, wird genannt** und zählt nie als null. Nach einer Stunde folgt ein neuer Versuch.
  - **Jede Zahl ist ein Knopf zu ihrer Quelle.** Der Verbrauch kennt dafür den Zeitraum „Letzte Woche“ und zeigt genau
    dieselben Zahlen.
  - **Nichts zählt doppelt.** Läufe für „Mein Produkt“ stehen auch im Verlauf, zählen hier aber nur als Schritt.
    Sitzungen und Abläufe zählen in der Woche, in der sie begannen, Probeläufe von Automationen gar nicht.
- **Grenzen:** Störungen veröffentlichter Produkte, die schon vorbei sind, merkt sich der Wächter nicht, deshalb fehlen
  sie. Was gerade gestört ist, steht direkt unter der Karte. Geprüfte Pull Requests und CI-Reparaturen erscheinen nur als
  Läufe im Verbrauch. Das Handy zeigt die Karte noch nicht. Wer ein Projekt aus der Liste entfernt, sieht seine
  Zeile nicht mehr, in der Summe bleibt es enthalten.
- **Folgen:** Neue Arbeit, die von selbst läuft, bekommt einen Wert in `What`, eine Quelle in `Sources`, einen Satz in
  `messages/week.ts` und einen Bereich in `AREAS`.
