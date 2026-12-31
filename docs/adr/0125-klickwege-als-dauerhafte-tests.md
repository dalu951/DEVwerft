# ADR-0125: Bestandene Klickwege bleiben als Tests im Projekt

- **Status:** angenommen (2026-12-31), ergänzt ADR-0063, ADR-0069 und ADR-0071
- **Kontext:** Der Probelauf benutzt jede Funktion einmal im Browser. Die Klickwege standen nur im Stand der App und
  gingen beim Zurückgehen verloren. Scheiterte einer nach einer Änderung, durfte der Agent ihn „berichtigen“. Machte ein
  Wunsch eine alte Funktion kaputt, konnte der Weg so an das kaputte Produkt angepasst werden, und niemand merkte es.
- **Optionen:** Playwright-Tests ins Projekt schreiben (braucht neue Pakete, und der Agent könnte sie ändern) · alles
  im Stand der App lassen (nicht lesbar, passt nach dem Zurückgehen nicht zum Code) · eine eigene Datei im Projekt,
  die nur DEVwerft schreibt
- **Entscheidung:**
  - **Eine Datei im Projekt** (`trial::keep`): `.devwerft/klickwege.json`, je Funktion der Weg, je Schritt eine Zeile.
    Sie steht in Git und braucht keine Pakete. Veröffentlicht wird sie nicht.
  - **Bestanden heißt aufgehoben.** Ab dann läuft der Weg bei jeder Endkontrolle mit, ohne Modell. Das gilt auch für
    alte Wünsche, die im Verlauf längst nicht mehr stehen.
  - **Scheitert ein aufgehobener Weg, ist zuerst das Produkt schuld.** Ohne neuen Wunsch wird der Agent nicht nach
    einem anderen Weg gefragt, es geht gleich in die Reparatur. Auch „Noch einmal ausprobieren“ ändert daran nichts.
  - **Nur ein Wunsch ändert einen Weg.** Gab es seit dem letzten Bestehen Wünsche, sieht ein Agent nach, der nur lesen
    darf. Er muss die Nummer des Wunsches nennen, der genau diese Funktion betrifft. Ohne gültige Nummer bleibt der
    Weg, und im Zweifel auch. Diese Antwort gilt, bis ein neuer Wunsch kommt.
  - **Der neue Weg muss erst bestehen.** Bis dahin steht im Projekt der alte. Danach nennen Verlauf und Commit
    Funktion und Wunsch. Schafft ein Wunsch eine Funktion ab, fällt ihr Weg ebenso weg.
  - **Der bauende Agent kommt nicht an die Datei.** Ändert er sie auf seinem Branch, stellt DEVwerft sie vor der
    Übernahme wieder her. Sein Auftrag nennt sie, damit er gar nicht erst etwas bricht.
  - **Zurückgehen nimmt sie mit.** Der letzte gesicherte Stand rückt auf den Commit mit den Klickwegen vor, wenn sich
    sonst nichts geändert hat.
  - **Ein selbst geänderter Text** (ADR-0071) zieht im selben Commit in der Datei nach.
- **Grenzen:** Ob ein Wunsch eine Funktion betrifft, beurteilt ein Modell. Irrt es, steht die Änderung wenigstens im
  Verlauf. Mit einem echten Modell ist das noch nicht erprobt. Ein gescheiterter Weg hält das Produkt wie bisher nicht
  auf: Nach drei Reparaturen steht offen da, was nicht klappt. Jeder Wunsch bringt einen Weg mehr und damit einige
  Sekunden. Beweist ein Weg nach einer Änderung nichts mehr, gilt die Funktion als nicht ausprobiert. Freie Sitzungen
  und der Mensch selbst können die Datei ändern. Geprüft wird nur in „Mein Produkt“.
- **Folgen:** Bestehende Produkte heben ihre Wege beim nächsten bestandenen Probelauf auf. Neue Wege, auf denen ein
  Agent in den Hauptstand schreibt, gehen über `Workshop::adopt`.
