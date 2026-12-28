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
  - **Eine Faustregel aus echten Zahlen.** Drei Probeläufe mit zusammen 142 Aufträgen zeigen: Der Plan hat zwei bis
    drei Schritte mehr als Funktionen, und jeder weitere Schritt ist teurer als der vorige (Sonnet: der erste rund
    4 Minuten und 1 $, der achte 19 Minuten und 4 $). Die Regel rechnet deshalb je Schritt mit Zuwachs statt mit
    einem festen Betrag.
  - **Der erste Messwert kommt vor der Schätzung.** Das Verstehen der Idee ist bei jedem Produkt fast gleich viel
    Arbeit. Dauer und Preis davon verraten, wie schnell und teuer dieser Agent auf diesem Rechner ist. Ein eigenes
    Modell brauchte im Probelauf dafür dreimal so lange und für die Schritte gut doppelt so lange.
  - **Gelernt wird aus dem Verhältnis von Ergebnis und Faustregel** der letzten acht fertigen Produkte. Lag die Regel
    daneben, rückt die Mitte nach. Lagen die Ergebnisse beieinander, wird die Spanne enger, streuten sie, wird sie
    weiter. Neuere und ähnliche Produkte zählen mehr. Andere Agenten und Modelle zählen wenig bei der Dauer und gar
    nicht beim Preis.
  - **Die Spanne soll vier von fünf Produkten enthalten.** Wie viele Schätzungen gestimmt haben, steht dabei.
  - **Während des Baus gibt es eine Aussicht** (`Tally::outlook`) aus dem Tempo der fertigen Schritte und der Zahl der
    offenen. Die Schätzung vom Anfang bleibt daneben stehen.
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
- **Grenzen:** Ein laufender Schritt wird nicht abgebrochen, die Grenze kann etwas überschritten werden. Die Faustregel
  stammt aus zwei Läufen mit Claude Sonnet, geprüft an einem dritten mit eigenem Modell. Alle drei bauten fast
  dieselbe kleine App ohne Anmeldung, und keiner kam bis zum Abschluss, der zählt deshalb wie ein mittlerer
  Schritt. Leitet man die Regel nur aus einem der beiden Sonnet-Läufe ab, liegt sie beim anderen rund ein
  Viertel daneben, also klar innerhalb der Spanne. Für größere Produkte und solche mit Anmeldung fehlt eine
  Messung. Meldet ein anderer Agent keinen Preis, steht dort nur die Zeit. Eine
  Grenze in Dollar greift nicht, wenn der Agent keine Kosten meldet, deshalb schlägt die App dort Stunden vor. Am
  Handy steht der Stand, setzen und erhöhen geht nur am Rechner. Produkte, die vor dieser Fassung begonnen
  wurden, zeigen nichts, weil ihre Zeit nicht mitgezählt wurde.
- **Folgen:** Wer `Crew` umsetzt, liefert `spent` und `forecast`. Neue Agentenstarts in „Mein Produkt“ laufen
  über den gebremsten Zähler des Weges und tragen die Art `product`.
- **Nachtrag (2026-12-27), vierter Probelauf:** Gemini 4 Neon über Vertex AI baute dieselbe Art App mit fünf
  Funktionen. Geschätzt waren 60 bis 210 Minuten. Die sechs Schritte des Plans dauerten 74 Minuten, danach standen
  noch vier Nacharbeiten aus, fertig wurde das Produkt nicht (ADR-0113). Die Zeit lag also in der Spanne, vor allem
  dank des Messwerts vom Produktbild. Die Kosten waren mit gerechneten 24,21 $ etwa doppelt so hoch wie die
  Faustregel für Sonnet (12,42 $), und die Schritte wurden kaum teurer. Das bestätigt, dass die App für andere
  Agenten keinen Preis aus der Regel ableitet. Die Zahlen der Regel bleiben, wie sie sind: Ein unfertiger Lauf eines
  anderen Modells ist kein Grund, sie zu verschieben.
- **Nachtrag (2026-12-28), fünfter Probelauf, der erste ganz fertige Bau:** Derselbe Auftrag noch einmal mit Gemini 4
  Neon, nach den Behebungen aus ADR-0113. Geschätzt waren 60 bis 180 Minuten, gebraucht hat er 121: 79 bis zum letzten
  der sechs Schritte, danach 42 für Endprüfungen, Sicherheitslücken in Paketen (29) und Bedienbarkeit. Gerechnet
  kostete er 28,01 $, davon 23,65 $ bis zum letzten Schritt. Die Nacharbeit machte also ein Drittel der Zeit, aber nur
  ein Sechstel der Kosten aus. Die Spanne hat das abgedeckt, die Regel bleibt.
