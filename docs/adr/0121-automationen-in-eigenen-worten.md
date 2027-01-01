# ADR-0121: Automationen in einem Satz anlegen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0077. Monatliche Termine und weitere
  Ereignisse gibt es seit ADR-0139
- **Kontext:** Wer eine Automation anlegte, stellte Auslöser, Wochentage und Uhrzeit einzeln ein. Dabei
  sagt „Jeden Montag um 8 die offenen Fragen zusammenfassen“ schon alles. Ein falsch verstandener
  Zeitplan fällt aber erst auf, wenn nachts etwas läuft oder am Morgen nichts da ist.
- **Optionen:** Agent liest jeden Satz (kostet Geld und Sekunden, geht nicht ohne Netz, und dieselben
  Worte ergeben nicht immer dasselbe) · fertiges Paket für Datumsangaben (für Rust gibt es keines,
  das deutsche und englische Wiederholungen versteht; alle raten bei Lücken) · eigene Regeln, die
  lieber fragen
- **Entscheidung:**
  - **Übliche Angaben liest der Kern selbst** (`automation::words::understand`), deutsch und englisch,
    unabhängig von der Sprache der Oberfläche. Gleicher Satz, gleiches Ergebnis.
  - **Nie eine geratene Uhrzeit.** Hat eine Angabe zwei Lesarten, fragt DEVwerft und bietet beide an:
    „at 8“, „um 3“, „abends“, „gegen 8“, „zwischen 8 und 10“, Mitternacht an einem einzelnen Tag, zwei
    Uhrzeiten. „Um 8“ ist im Deutschen eindeutig, weil die Uhr dort bis 24 zählt. Nur ein bis fünf Uhr
    fragt nach, dann ist meist der Nachmittag gemeint.
  - **Was der Zeitplan nicht kann, sagt DEVwerft:** alle zwei Wochen, monatlich, stündlich, einmalig, ab
    oder bis zu einem Datum, Feiertage. Es wird nicht stillschweigend etwas Ähnliches daraus.
  - **Tage im Auftrag zählen nicht.** „Jeden Montag um 8 sagen, was seit Freitag geschah“ läuft montags.
    Es gilt, was eine Gewohnheit ausdrückt („jeden“, „montags“, „täglich“). Beiläufige Tage führen zur
    Frage, ob das jede Woche gemeint ist.
  - **Aus dem Auftrag verschwindet nur die Zeitangabe.** Bei Ereignissen bleibt der Satz ganz, denn in
    „wenn ein Issue mit Fehlermeldung kommt“ steckt eine Bedingung, die nur der Agent prüfen kann. Text
    in Anführungszeichen und „von mir“ werden zusätzlich zum Filter.
  - **Agent nur auf Klick** (`ask_agent`), und nur, wenn im Satz keine Zeit zu finden war. Er liest nur und
    darf Tage und Ereignis nennen. Eine Uhrzeit schlägt er vor, wählen muss sie der Mensch. Budget,
    Vertrauensprüfung und Anmeldung gelten wie bei jedem Start von Hand.
  - **Gespeichert wird erst nach „So habe ich es verstanden“** mit den nächsten drei Terminen. Dort steht
    dasselbe Formular wie bisher, schon ausgefüllt. Neue Automationen bleiben aus (ADR-0077).
  - **Neun Vorlagen** führen auf denselben Blick.
- **Folgen und Grenzen:**
  - Die Listen in `crates/devwerft-core/tests/automation_words.rs` sind die Zusage. Wer eine Regel ändert,
    ergänzt dort den Satz.
  - Andere Sprachen führen zur Rückfrage nach Tagen und Uhrzeit.
  - „Werktags“ und „Wochentag“ heißen Montag bis Freitag. Feiertage kennt DEVwerft nicht.
  - Steht im Auftrag selbst eine Uhrzeit („ob die Sicherung um 3 Uhr lief“), fragt DEVwerft einmal zu oft
    nach. Das ist gewollt.
  - Neue Auslöser brauchen einen Eintrag in `words::events` und einen Fall in der Liste.
