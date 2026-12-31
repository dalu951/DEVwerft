# ADR-0141: Große Umstellungen in „Mein Produkt“

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0091, ADR-0125 und ADR-0128
- **Kontext:** Die tägliche Pflege bleibt bei Aktualisierungen in den Bereichen, die das Projekt erlaubt. Neue
  Hauptversionen überging sie still. So altert ein Produkt unbemerkt, bis eine Lücke nur noch mit einem großen Sprung zu
  schließen ist. Die geführte Umstellung (ADR-0091) gab es nur in der Repo-Pflege, mit Pull Request und Diff. Wer nicht
  programmiert, kann beides nicht beurteilen.
- **Optionen:** von selbst umstellen (kostet ungefragt und kann das Produkt verändern) · auf die Repo-Pflege verweisen
  (setzt Fachwissen voraus) · einmal im Monat fragen, in einer Kopie umstellen und mit den aufgehobenen Klickwegen
  beweisen, dass noch alles geht
- **Entscheidung:**
  - **Höchstens ein Vorschlag in 31 Tagen** (`journey::overhaul`), am Ende einer bestandenen Pflege. Zuerst kommen
    Bausteine mit einer Lücke, die der Sprung schließt, dann der größte Rückstand. Die Karte nennt Grund, Dauer und
    Kosten, ohne Ja passiert nichts. Ein offener Vorschlag wird täglich abgeglichen und verschwindet, wenn er sich
    erledigt hat.
  - **Nur wenn sich das Ergebnis beweisen lässt:** Es gibt aufgehobene Klickwege, und beim letzten Probelauf klappten alle.
  - **„Später“ gilt 92 Tage für alle Umstellungen.** Kommt eine Lücke hinzu, die beim Aufschieben noch nicht bekannt war,
    kommt derselbe Vorschlag sofort zurück. Ein anderer Baustein wartet trotzdem, bis der Monat um ist. Auch eine schon
    zugesagte Umstellung lässt sich noch verschieben, solange sie nicht läuft.
  - **Umgestellt wird in einer Arbeitskopie** (`journey::annex`), mit dem Ablauf aus ADR-0091 samt Wartefrist und
    Prüfungen. Danach spielt DEVwerft dort alle aufgehobenen Klickwege durch. Sie kommen aus dem Hauptstand, denn in der
    Kopie hat ein Agent gearbeitet. Übernommen wird genau der ausprobierte Commit, über `Workshop::adopt` und damit auch
    mit der Probe an einer Kopie der Daten (ADR-0069).
  - **Abgelehnt wird,** wenn ein Klickweg nicht klappt oder nicht gespielt wurde, neue Fehler auftauchen, ein Schlüssel im
    Browser ankommt oder eigene Tests verloren gingen. In der Repo-Pflege beurteilt das ein Mensch am Diff, hier nicht.
  - **Ein Fehlschlag hält nichts auf.** Das Produkt bleibt, wie es war, die Karte sagt es, und der Baustein ruht 92 Tage.
    Von Hand geht es sofort noch einmal.
  - **Nutzungsgrenze und fehlendes Netz** sind kein Fehlschlag, der Weg wartet wie sonst. Der nächste Anlauf beginnt von
    vorn. Nach dem dritten Abbruch gilt die Umstellung als gescheitert, sonst zahlte man endlos für halbe Anläufe.
    *Ersetzt durch [ADR-0157](0157-umstellung-nach-neustart-fortsetzen.md): Es geht am letzten fertigen Schritt weiter,
    gezählt werden nur Anläufe ohne Fortschritt.*
  - **Ändert der Mensch das Produkt währenddessen,** kommt das in die Kopie und wird mitgeprüft, bevor sie übernommen
    wird. Passt beides nicht zusammen, gewinnt der Mensch.
  - **Dauer und Kosten** schätzt `Journey::overhaul_guess` nach dem Tempo der ersten Fassung und nach der letzten
    Umstellung (ADR-0111). Bis dahin ist die Spanne absichtlich weit.
- **Konsequenzen:** Produkte ohne aufgehobene Klickwege bekommen keinen Vorschlag, etwa Programme ohne Oberfläche oder
  Rechner ohne Browser. Auch Übernommenes aus Baukästen, das an echten Einträgen hängt (ADR-0127), ist ausgenommen: Seine
  Zugangsdaten kommen in keine Kopie, an der ein Agent arbeitet. Es gibt den Vorschlag nur für die Paketwelten aus ADR-0091. Die Klickwege decken ab, was jede Funktion im
  Kern tut, nicht jeden Sonderfall. Die Schätzung beruht auf Attrappen und den Probebauten aus ADR-0111, nicht auf echten
  Umstellungen. Das Handy zeigt nur die Einträge im Verlauf.
