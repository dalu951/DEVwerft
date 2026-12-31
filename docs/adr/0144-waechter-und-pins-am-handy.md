# ADR-0144: Wächter und Pins am Handy

- **Status:** angenommen (2026-12-31), ergänzt ADR-0073, ADR-0078, ADR-0103 und ADR-0110
- **Kontext:** Ob das veröffentlichte Produkt noch läuft und ob ein Pin eine Frage hat, stand nur am Rechner.
  Wer unterwegs war, erfuhr beides erst zu Hause, und die Pins standen so lange still.
- **Entscheidung:**
  - **Übersicht ohne Nachfrage:** `ProjectBrief` bekommt zwei freiwillige Felder: `online` (Zustand und letzter
    Blick des Wächters) und `pins` (offen, laufend, wartend). `look_again` vergleicht sie wie alles andere, was
    das Handy sofort wissen soll. Oben steht, was den Menschen braucht. Sonst steht dort ein Satz, dass alles
    läuft, aber nur, wenn jedes veröffentlichte Produkt nachgesehen und in Ordnung ist. Es zählt der älteste Blick.
  - **Zustand gehört zu „Mein Produkt“:** kein eigener Schalter. Die Ansicht trägt den Stand des Wächters mit.
    „Fehler reparieren lassen“ schickt denselben Wunsch wie der Knopf am Rechner und braucht die Freigabe für
    Antworten.
  - **Zwei Fähigkeiten für Pins:** `pins` zum Ansehen, `steer` zum Antworten, Anhalten und Fortsetzen. Beide sind
    nach dem Update aus. `steer` wirkt nur mit `pins` und Fernsteuerung.
  - **Vorsichtig vom Handy aus:** Ein Pin, den das Handy antreibt, trägt `Thread::afar` und läuft in der Stufe
    „Vorsichtig“, egal was am Rechner eingestellt ist. Das gilt über Pausen hinweg, bis er ein Ergebnis hat oder
    jemand ihn am Rechner fortsetzt. Läuft ein Pin gerade mit mehr Rechten, nimmt er vom Handy keine Nachricht
    an. Man hält ihn zuerst an.
  - **Fertige Arbeit übernimmt der Rechner:** Nur dort lässt sie sich ansehen. Vom Handy geht sie höchstens mit
    einer Nachricht zurück. Budget, Regeln der Konten und Freigabe des Projekts gelten wie bei jedem Start.
  - **Auszug statt Brett (`lead/afar.rs`):** Titel, Zustand, Grund, Bericht, Schritt. Keine Aufträge, Dateien oder
    Ordner. Zugangsdaten werden verdeckt, lange Texte gekürzt. Höchstens 40 offene und fünf beendete Pins, der
    Rest steht als Zahl da. Was den Menschen braucht, fällt nie als Erstes weg.
  - **Ein Pin wartet erst, wenn die Leitung fertig überlegt hat.** Oft hilft sie selbst, dann wäre der Hinweis
    umsonst gewesen.
- **Verträglichkeit:** Ein älteres Handy überliest die neuen Felder. Ein älterer Rechner nennt die Fähigkeiten nicht,
  dann zeigt das Handy die Pins gar nicht. Den Zustand schickt der Rechner als Text, damit ein älteres Handy an einem
  neuen Zustand nicht scheitert. Es zeigt dann „unklar“.
- **Verworfen:**
  - *Eigene Nachricht für Pins und Wächter:* Ungefragte Nachrichten, die ein altes Handy nicht kennt, trennen die
    Verbindung.
  - *„Jetzt nachsehen“ am Handy:* Der Rechner sieht ohnehin mindestens alle 15 Minuten nach.
  - *Neu veröffentlichen vom Handy:* Online geht nichts, was niemand am Rechner gesehen hat.
- **Grenzen:** Der Leitung selbst schreibt man nur am Rechner. Andere parallele Agenten setzt das Handy nicht fort
  (ADR-0078). Der Rechner muss an sein. Auf echten Telefonen nicht geprüft.
- **Folgen:** Was ein Produkt später von selbst repariert und bestätigt haben möchte, wird ein `Need` in „Mein
  Produkt“. Dann erscheint es ohne neue Ansicht am Handy. Ansichten, die einen Stand vom Rechner offen halten, erben
  von `Remote` (`src/lib/remote.svelte.ts`).
