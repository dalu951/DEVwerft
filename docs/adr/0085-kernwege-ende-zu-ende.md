# ADR-0085: Kernwege Ende zu Ende, ohne Maus

- **Status:** angenommen (2026-12-24), ersetzt in ADR-0038 die Browser-Stufe von Hand, ergänzt ADR-0056
- **Kontext:** Kern und Oberfläche hatten viele Tests, aber keiner bediente die fertige App. Ob ein
  Weg vom ersten Klick bis zum Ergebnis funktioniert, zeigte sich erst von Hand. Ob die App ohne Maus
  und mit Bildschirmleser bedienbar ist, hatte niemand gemessen. „Mein Produkt“ verlangt genau das von
  den Produkten, die es baut (ADR-0072).
- **Entscheidung:**
  - **Echte App:** `npm run e2e` startet das gebaute Programm unter Linux und spielt fünf Wege durch:
    Projekt anlegen, freie Sitzung, Feature bauen, „Mein Produkt“ und Prüfen. Git, npm, Abschottung und
    Dateien sind echt. Nur der Agent und `ecc` sind nachgebaut (`e2e/attrappen`). Kennt die Attrappe
    einen Auftrag nicht, scheitert sie laut. Geprüft wird auch das Ergebnis: Dateien, Branch, Commit.
  - **Nur Tastatur:** Der Durchlauf geht mit dem Tabulator zum Element mit dem gesuchten Namen und
    drückt dort Eingabe. Kommt er nicht hin, fehlt der Name oder sieht man nicht, wo man steht, ist er rot.
  - **Hürden messen:** Auf jeder Station und in jedem Bereich prüft axe-core die Seite, hell und dunkel.
    „serious“ und „critical“ sind Fehler, Ausnahmen gibt es keine.
  - **Direkt am WebKitWebDriver:** Unter Linux reicht `tauri-driver` nur weiter und müsste erst gebaut
    werden. Rund 100 Zeilen für den W3C-Standard ersetzen ihn und jedes weitere Paket.
  - **Jeder für sich:** Jeder Durchlauf hat eigenen Heimordner, Bildschirm und Treiber. Drei laufen
    gleichzeitig. In der CI nutzen sie die App, die der Rust-Job ohnehin baut, und kosten dort rund
    eine Minute. Scheitert einer, liegen Bild, Seitentext und Ausgabe in `target/e2e` und am CI-Lauf.
- **Was dabei auffiel und behoben ist:**
  - Umschalt+Tab verließ unter Linux jeden Dialog: WebKitGTK meldet dort `Unidentified` statt `Tab`.
    Palette, „Alle Projekte“, „Datei öffnen“ und Ersteinrichtung hielten den Fokus gar nicht. Alle nutzen
    jetzt `focusTrap.ts`, `scripts/dialog-guard.test.mjs` prüft das.
  - `all: unset` hatte an vielen Knöpfen den Fokusrahmen gelöscht. Er gilt jetzt überall.
  - Schrift war an vielen Stellen zu blass, hell wie dunkel. Feste Textfarben sind durch Variablen ersetzt.
  - Orca sagte die Befehlspalette beim Öffnen nicht an: Wegen `aria-activedescendant` galt der Eintrag als
    fokussiert, nicht das Suchfeld. Jetzt nennt eine Statuszeile den gewählten Treffer.
- **Verworfen:**
  - *Playwright gegen die Oberfläche mit nachgebildetem Kern:* schneller, prüft aber gerade die
    Verbindung nicht, an der Wege brechen, und in einem anderen Browser als dem der App.
  - *Warten mit festen Pausen:* macht Durchläufe langsam und wacklig. Gewartet wird nur auf Sichtbares.
- **Grenzen:**
  - Nur Linux. Für WKWebView unter macOS gibt es keinen Treiber, Windows ist noch nicht eingebaut.
  - Die Attrappe antwortet immer brauchbar. Ob echte Modelle das tun, zeigen Probeläufe und ADR-0059.
  - Die Bereiche werden mit einem kleinen Projekt gemessen. Ansichten, die erst mit Pull Requests,
    Konflikten oder viel Verlauf entstehen, sind nicht dabei, die Handy-Oberfläche auch nicht.
  - axe-core findet nur einen Teil aller Hürden und ist kein rechtlicher Nachweis.
  - Mit Bildschirmleser von Hand geprüft: nur Orca, in Auszügen (Seitenleiste, Befehlspalette,
    „Datei öffnen“). Orca 46 hält in Webansichten unter Linux getippte Buchstaben auch in Textfeldern für
    eigene Befehle. Das kann die App nicht ändern, Einfügen+Z schaltet es in Orca ab. NVDA und VoiceOver brauchen echte Windows- und Mac-Rechner und stehen aus.
