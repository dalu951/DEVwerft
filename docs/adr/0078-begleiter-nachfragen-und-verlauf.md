# ADR-0078: Begleiter 2: unterwegs nachfragen, ansehen, abnehmen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0015, ADR-0026, ADR-0070 und ADR-0075
- **Kontext:** Das Handy sah nur, was während der Verbindung geschah, und konnte Aufträge starten,
  aber nicht weiterführen. Wer unterwegs „Mach den Knopf noch grün“ schreiben wollte, brauchte den
  Rechner. Vom Handy gestartete Sitzungen fehlten sogar im Verlauf. Gebaut wird in drei Teilen:
  Folgenachrichten und Verlauf, „Mein Produkt“, Änderungen mit PR- und CI-Status. Diese ADR legt fest,
  was für alle drei gilt.
- **Entscheidung:**
  - **Anfragen mit eigener Antwort:** Neues läuft über ein einziges Nachrichtenpaar, `ask` und `reply`,
    mit einer Nummer. Der Inhalt bleibt auf der Leitung roh. Kennt der Rechner eine Anfrage nicht, sagt
    er das, statt die Verbindung zu trennen. Langsame Anfragen halten nichts anderes auf.
  - **Beide Seiten dürfen verschieden alt sein:** Die Protokollkennung bleibt `devwerft/begleiter/1`.
    Ungefragt schickt der Rechner nur Nachrichten, die auch ältere Handys kennen, neue Felder übergehen
    sie. Das Handy fragt nur, was der Rechner in `abilities` nennt. Unbekannte Nachrichten übergehen
    ab jetzt beide.
  - **Jede Fähigkeit hat einen Schalter am Rechner und ist nach dem Update aus.** Ein Update soll nicht
    still erweitern, was ein gekoppeltes Gerät darf. Geprüft wird an genau einer Stelle, in
    `devwerft_link`, bevor die Anfrage die App erreicht. „Nachrichten annehmen“ braucht zusätzlich
    Fernsteuerung und Verlauf.
  - **Das Handy nennt nur Kennungen, nie Pfade.** Es bekommt nur, was zu einem Projekt aus der
    Projektliste gehört. Ordner stehen in keiner Antwort als eigenes Feld. Was der Agent selbst schreibt,
    kann aber Pfade enthalten.
  - **Aufträge vom Handy sind immer „Vorsichtig“ und fragen nach**, auch in einer Sitzung, die am
    Rechner „Selbstständig“ läuft. Die Nachricht trägt dafür ein Kennzeichen in der Warteschlange, das
    einen Neustart übersteht. Ein verlorenes Handy bekommt so nie mehr Rechte als bisher.
  - **Ein Weg für alle:** Auch ein Start vom Handy ist jetzt eine Nachricht in der Warteschlange einer
    Sitzung (ADR-0070). Damit steht er im Verlauf, hat einen Stand zum Zurückgehen (ADR-0075) und lässt
    sich an beiden Geräten weiterführen. Wer die Sitzung am Rechner offen hat, sieht sofort mit.
  - **Stücke statt Mitschrift:** Das Handy holt das Ende der Unterhaltung und danach nur, was neu ist
    oder sich noch ändern kann. Die Ereignisse sind nur der Anstoß dazu. So gibt es keine doppelten oder
    verlorenen Einträge, auch nicht nach einem Funkloch. Ein Stück bleibt unter der Höchstgröße einer
    Nachricht, sehr lange Texte sind gekürzt.
  - **Lesen übersteht Unterbrechungen:** Kam eine Nachricht in mehreren Paketen und dazwischen ein
    Ereignis, ging ihr Anfang verloren. Mit längeren Nachrichten wäre das aufgefallen. Angefangene
    Zeilen bleiben jetzt erhalten.
  - **„Mein Produkt“ ist zweierlei Fähigkeit:** „Zeigen“ liefert Stand, Fragen und die Bilder des
    Probelaufs, „Antworten und Wünsche“ braucht zusätzlich die Fernsteuerung. Gebaut wird danach wie
    immer: vorsichtig, geprüft und im Budget (ADR-0039). Freigaben neuer Inhalte im Projekt, Zurückgehen
    und Veröffentlichen bleiben am Rechner.
  - **Bestätigt wird, was man gesehen hat:** Das Handy schickt nur Nummern aus dem gezeigten Bild und
    dessen Kennzeichen. Hat sich das Bild inzwischen geändert, gilt die Antwort nicht.
  - **Bilder kommen in Stücken** und erst, wenn sie zu sehen sind. Eine zu große Antwort lehnt der
    Rechner ab, statt dass die Verbindung reißt.
  - **Nachsehen statt Zusenden:** Solange „Mein Produkt“ offen ist, fragt das Handy alle paar Sekunden
    nach. Eine neue Nachricht von selbst verstünden ältere Handys nicht.
  - **Änderungen, Pull Requests und CI nur zum Lesen:** Erst kommt die Liste der Dateien, dann auf Tippen
    eine davon. Dateien, die üblicherweise nur Zugangsdaten enthalten, zeigt allein der Rechner, bekannte
    Schlüssel werden in allen Zeilen und im CI-Protokoll verdeckt. Annehmen, Ablehnen und Zusammenführen bleiben am Rechner.
- **Verworfen:**
  - *Neue Protokollkennung:* Ein altes Handy käme dann gar nicht mehr hinein.
  - *Den ganzen Verlauf beim Verbinden schicken:* Unterwegs zu viel, und das meiste liest niemand.
  - *„Sofort sagen“ vom Handy:* Die Nachricht käme in einen Lauf, der womöglich „Selbstständig“ arbeitet,
    und umginge damit die vorsichtige Stufe.
  - *Verlauf auf dem Handy speichern:* Ein verlorenes Gerät soll keine Unterhaltungen enthalten.
- **Folgen und Grenzen:**
  - Kimi Code kennt keine vorsichtige Stufe und lässt sich deshalb vom Handy nicht fortsetzen.
  - Nur Claude Code fragt unterwegs nach. Andere Agenten lehnen ab, was in der vorsichtigen Stufe nicht
    erlaubt ist (ADR-0026).
  - Unterhaltungen aus „Parallel“ lassen sich lesen, aber nicht fortsetzen. Feature-Abläufe erscheinen
    wie bisher nur, solange sie laufen oder gerade fertig sind.
  - Die Liste zeigt je Projekt die letzten zehn Unterhaltungen und alles, was läuft.
  - Anhänge lassen sich vom Handy nicht mitschicken.
  - Zugangsdaten erkennt DEVwerft an Dateinamen und bekannten Mustern. Ungewöhnliches kann durchrutschen.
  - Pull Requests und CI stehen am Handy als Text, ohne Link zum Dienst. Den Stand der CI gibt es für die
    ersten zehn Pull Requests, bei langsamen Diensten für weniger.
- **Nachweis:** In den echten Apps mit echtem Claude Code und nachgestelltem Modell durchgespielt:
  koppeln, starten, einreihen, zurückholen, freigeben, abschalten. Dazu Handy und Rechner vom Stand vor
  dieser Änderung jeweils mit der neuen Gegenseite: starten, verfolgen und freigeben geht wie bisher.
  In einer Sitzung auf „Selbstständig“ lief der Auftrag vom Handy vorsichtig, der nächste vom Rechner
  wieder selbstständig. Unterwegs eine Frage zu
  „Mein Produkt“ beantwortet, das Ergebnisbild angesehen und einen Wunsch geschickt, dann Änderungen,
  Pull Request und rote CI eines nachgestellten Gitea angesehen. Von zwei
  vorgemerkten Sitzungen (ADR-0079) lief die mit einer Nachricht vom Handy nur einmal, die andere ging zur
  vereinbarten Zeit von selbst weiter. Nicht auf echten Telefonen geprüft.
- **Nachtrag (2026-12-24):** Kimi Code und OpenCode fragen jetzt auch unterwegs nach, und Kimi lässt sich vom
  Handy fortsetzen (ADR-0082).
