# ADR-0087: Große Pull Requests vollständig und auf Wunsch doppelt prüfen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0018, ADR-0046 und ADR-0049
- **Kontext:** Der Diff eines Pull Requests wurde bei 80.000 Zeichen abgeschnitten. Alles dahinter blieb
  ungeprüft, und das Review konnte trotzdem „Sieht gut aus“ sagen. Gerade mit Agenten werden Pull
  Requests größer. Außerdem irrt ein einzelnes Modell unbemerkt: Es übersieht Fehler und meldet welche,
  die keine sind.
- **Entscheidung:**
  - **Portionen statt Abschneiden (`review::plan`):** Ein Auftrag enthält höchstens 80.000 Bytes Diff.
    Unter Windows sind es 20.000, wenn ein Agent den Auftrag als Argument bekommt: Mehr als 32.767
    Zeichen nimmt Windows dort nicht an. Claude Code bekommt lange Aufträge über stdin.
    Dateien bleiben ganz, wenn sie passen, sonst wird zwischen Abschnitten geteilt und nur notfalls
    mitten darin, mit neu berechneten Zeilennummern und zehn Zeilen Überlappung. Jede Portion ist eine
    neue Unterhaltung, sonst läse der Agent alles Frühere jedes Mal mit.
  - **Zusammenführen:** Jede Portion notiert, was die anderen wissen müssen, etwa geänderte Signaturen.
    Ein letzter Lauf ohne Diff schreibt die Zusammenfassung und meldet Widersprüche zwischen den Teilen.
    Befunde streichen kann er nicht.
  - **Nichts fällt still weg:** Der Bericht nennt geprüfte Dateien und zu jeder anderen den Grund:
    erzeugt, Binärdatei, zu viel für einen Durchgang, überlange Zeilen, abgebrochen. Fehlt eine nötige
    Prüfung, gibt DEVwerft den Pull Request nicht frei. Erst teilen, dann bereinigen (ADR-0046): Beim
    Bereinigen können Zeilen entstehen, die sonst einen Dateikopf vortäuschen könnten.
  - **Grenzen für den Verbrauch:** Von Hand höchstens 960.000 Bytes Diff, ohne Aufsicht 480.000. Fremde
    können einem öffentlichen Projekt riesige Pull Requests schicken. Reicht der Platz nicht, fallen
    Texte und Testdaten zuerst weg.
  - **Kosten vorab:** Ab zwei Portionen fragt DEVwerft vor dem Start und nennt Läufe, Tokens und Preis.
    Der Preis je Token kommt aus den letzten eigenen Läufen mit demselben Modell. Eine Preisliste im
    Programm wäre bald falsch. Jeder Lauf geht weiter durch das Budget, und die Prüfung lässt sich anhalten.
    Was der Mensch anhält, beginnt der Hintergrund bis zum Neustart nicht wieder.
  - **Zweite Meinung:** Je Projekt kann ein anderer Agent mitprüfen. Beide sehen einander erst, wenn sie
    fertig sind. Dann nimmt jeder genau einmal Stellung: einig, dagegen oder unsicher, mit Begründung.
    Derselbe Befund steht einmal da, mit der strengeren Einstufung.
  - **Uneinigkeit entscheidet der Mensch:** Auch ein bestrittener schwerer Befund hält das Urteil auf
    „Nachbessern“. Sonst könnte ein getäuschter Agent den anderen überstimmen.
  - **Abbrüche kosten nicht alles:** Hört ein Agent mittendrin auf, bleibt das Geprüfte erhalten und der
    Rest steht als Lücke im Bericht.
- **Verworfen:**
  - *Ein größerer Auftrag:* passt nicht in jedes Modell, und lange Eingaben werden oberflächlicher gelesen.
  - *Diskutieren bis zur Einigkeit:* kostet offen viel, und Modelle geben einander schnell nach.
  - *Mehrheitsentscheid mit drei Agenten:* dritte Rechnung, und Mehrheit ist kein Beleg.
  - *Nur Befunde zeigen, bei denen beide einig sind:* verliert gerade die, die einer übersehen hat.
- **Grenzen:**
  - Fehler, die erst aus zwei Portionen zusammen entstehen, fallen nur über die Notizen auf.
  - Bricht eine Prüfung im Hintergrund ab, gilt der Stand als geprüft. Den Rest holt „Erneut prüfen“.
  - Die Schätzung kennt nur die Größe des Diffs. Liest ein Agent viel im Projekt nach, wird es teurer.
    Agenten ohne Kostenangabe zeigen nur Tokens.
  - Zu höchstens 30 Befunden und einer Portion Code nimmt ein Agent Stellung, die schwersten zuerst.
    Was übrig bleibt, trägt „ohne Gegenprüfung“.
  - Was der Kommentar beim Dienst nicht fasst, nennt er als Zahl. In DEVwerft steht alles.
