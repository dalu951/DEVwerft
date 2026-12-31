# ADR-0146: Vorlieben über Produkte hinweg, gemerkt nur nach einem Ja

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039 und ADR-0041
- **Kontext:** „Große Schrift, deutsch, keine Anmeldung“ musste man bei jedem Produkt neu sagen. Die Lernschleife
  (ADR-0021) arbeitet je Projekt und richtet sich an Entwickler.
- **Optionen:** ein Agent liest alle Wünsche und fasst Vorlieben zusammen (kostet, und fremde Produkte gerieten in den
  Auftrag) · ähnliche Sätze vergleichen und den Satz selbst vorschlagen (dann stehen Namen und Adressen im Vorschlag;
  im Deutschen lassen sie sich nicht sicher erkennen, weil jedes Hauptwort groß beginnt) · feste Themen mit Mustern
- **Entscheidung:**
  - **15 feste Themen** in `journey::taste`, je mit einem Muster für Deutsch und Englisch. Vorgeschlagen wird immer der
    fertige Satz der Oberfläche, nie einer des Menschen. So kann nichts Persönliches hineingeraten. Verglichen wird auf
    dem Gerät.
  - **Gezählt wird nur, was der Mensch selbst sagt:** Idee, Wünsche, eigene Antworten und Änderungen am Aussehen.
    Empfehlungen des Agenten, der gewählte Stil, Beispielideen und an eine Stelle geheftete Wünsche zählen nicht. Verneintes,
    Fragen und „zum Umschalten“ auch nicht.
  - **Ab zwei Produkten fragt DEVwerft** in „Mein Produkt“ und „Design“. Gespeichert wird erst nach einem Ja. Nach einem Nein oder
    dem Löschen kommt das Thema nicht wieder. Das Gegenteil einer Vorliebe schlägt es nie vor.
  - **Eigene Sätze** trägt der Mensch selbst ein. Was nach Zugangsdaten aussieht, lehnt der Kern ab.
  - **Jedes Produkt hält fest, was für es gilt** (`Journey::taste`). Spätere Änderungen an der Liste berühren es nicht. Der Agent
    bekommt die Sätze mit dem Ziel. Was in der Idee steht, geht vor.
  - **Schrift, Hell und Dunkel, Kontrast und Animationen** setzt `dress` außerdem gleich im Design. Ein Stil, der von sich aus
    dunkel ist, bleibt es.
  - **Übernommenes (ADR-0127)** bekommt keine Vorlieben, denn es ist schon gestaltet. Gezählt wird es wie jedes Produkt.
  - **Abschalten** geht vor dem Start und am Produktbild. Das Bild entsteht dann neu, und das Design geht mit zurück.
- **Grenzen:** Andere Wünsche als die 15 erkennt DEVwerft nicht. Muster übersehen manche Formulierung, das ist gewollt. Der
  Verlauf eines Produkts reicht 200 Einträge zurück, ältere Wünsche zählen nicht mehr. Am Handy sind die Vorlieben zu sehen,
  aber nicht abzuschalten. Wie gut echte Modelle sich daran halten, ist nicht erprobt.
- **Folgen:** Ein neues Thema braucht ein Muster und den Satz in `i18n/messages/taste.ts`. `journey_taste.rs` prüft, dass beide
  zusammenpassen und keine Beispielidee darunter fällt. Die Datei `vorlieben.json` gehört zur Sicherung der App-Daten.
