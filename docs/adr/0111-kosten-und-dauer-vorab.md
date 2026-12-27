# ADR-0111: Dauer und Kosten vorab zeigen, mit einer Grenze je Produkt

- **Status:** angenommen (2026-12-27), ergänzt ADR-0039 und ADR-0049
- **Kontext:** Wer „Genau so bauen“ anklickt, erfuhr bisher weder, wie lange es dauert, noch, was es kostet. Zwei
  echte Probeläufe mit Claude Sonnet brauchten 33 Minuten und 7,92 $ (5 von 8 Schritten) und 73 Minuten und
  16,87 $ (8 von 9). Eine Bremse gab es nur als Monatsbudget über alles, und Einsteiger stellen das kaum vorher ein.
- **Optionen:** den Agenten schätzen lassen (kostet selbst und ist geraten) · ein fester Betrag je Funktion (wirkt
  genau, ist es aber nicht und veraltet mit jedem Modell) · erst während des Baus mitzählen (zu spät für die
  Entscheidung) · eine Spanne aus eigenen früheren Produkten, sonst grob nach den Probeläufen
- **Entscheidung:**
  - **Immer eine Spanne** (`journey::effort`). Sie wächst mit der Zahl der Funktionen, dazu kommt ein fester Teil für
    Planung und Endkontrolle. Lässt man etwas weg, passt sie sich sofort an.
  - **Gelernt wird aus fertigen eigenen Produkten** mit demselben Agenten und demselben eingestellten Modell, aus
    den letzten fünf. Bei nur einem bleibt die Spanne weiter. Ohne Erfahrung gelten die Probeläufe, und die
    Anzeige nennt das grob geschätzt.
  - **Dollar nur, wo Dollar anfallen.** Beim Abo und beim eigenen Modell steht die Zeit, beim Abo dazu das
    Restkontingent, wenn der Agent es meldet. Ist die Art der Anmeldung unbekannt, steht dabei, wann der Betrag gilt.
  - **Die Schätzung steht ab Baubeginn fest.** Sonst sähe sie am Ende besser aus, als sie war.
  - **Gezählt wird Arbeitszeit** je Schritt, ohne Pausen und Wartezeiten. Die Kosten kommen aus dem Verbrauch, dort
    hat „Mein Produkt“ jetzt eine eigene Art (`product`) statt der des Feature-Ablaufs.
  - **Eine Grenze je Produkt,** in Dollar oder Stunden. Eingetragen ist sie nur bei Bezahlung nach Verbrauch, beim
    Anderthalbfachen der oberen Schätzung. Geprüft wird vor jedem Agentenstart (`Meter::guarded`) und vor jedem
    Schritt. Am Halt steht das Feld zum Erhöhen, wie beim Monatsbudget.
  - **Sie gilt nur bis zur ersten fertigen Fassung.** Danach zählt das Monatsbudget. Sonst hielte sie irgendwann die
    tägliche Pflege an, lange nachdem jemand sie vergessen hat.
- **Grenzen:** Ein laufender Schritt wird nicht abgebrochen, die Grenze kann etwas überschritten werden. Die groben
  Werte stützen sich auf zwei Läufe mit einem Modell, für andere Agenten ist nur die Zeit angegeben. Eine
  Grenze in Dollar greift nicht, wenn der Agent keine Kosten meldet, deshalb schlägt die App dort Stunden vor. Am
  Handy steht der Stand, setzen und erhöhen geht nur am Rechner. Produkte, die vor dieser Fassung begonnen
  wurden, zeigen nichts, weil ihre Zeit nicht mitgezählt wurde.
- **Folgen:** Wer `Crew` umsetzt, liefert `spent` und `forecast`. Neue Agentenstarts in „Mein Produkt“ laufen
  über den gebremsten Zähler des Weges und tragen die Art `product`.
