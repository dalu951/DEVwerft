# ADR-0080: Einblick in die Geschichte und geführte Fehlersuche

- **Status:** angenommen (2026-12-23), ergänzt ADR-0043, ADR-0045 und ADR-0051
- **Kontext:** Der Bereich „Git“ zeigte die letzten 30 Commits als Liste. Woher eine Zeile kommt, was
  mit einer Datei geschah und seit wann ein Fehler auftritt, ließ sich nur im Terminal klären. Große
  Projekte haben zehntausende Commits, die Ansicht muss trotzdem flüssig bleiben. Die Fehlersuche
  führt Code aus alten Commits aus. Das darf weder ungesicherte Änderungen noch das Repository berühren.
- **Entscheidung:**
  - **Verlauf (`git::graph`):** libgit2 bestimmt Reihenfolge und Spuren aller Commits einmal, `Graphs`
    hält das Ergebnis im Speicher, bis sich ein Branch oder Tag bewegt. Die Oberfläche holt nur
    sichtbare Abschnitte und zeichnet nur, was zu sehen ist. Mehr als 12 Spuren liegen übereinander.
  - **Herkunft und Dateiverlauf (`git::origin`):** Das macht `git` selbst, denn libgit2 verfolgt keine
    Umbenennungen über den ganzen Verlauf. Die Herkunft rechnet mit dem Text im Editor, auch wenn er
    noch nicht gespeichert ist. Programme aus Git-Einstellungen (`textconv`, `ext-diff`) laufen nicht.
  - **Eigener Ordner für alte Stände (`git::replay`, `hunt`):** Jeder Stand entsteht im Datenordner der
    App mit eigenem Index. Es gibt dafür keine Git-Arbeitskopie, keinen Branch und dort kein `.git`. Der
    alte Code findet den Weg zum Repository so nicht, und Projektordner, Index und Branches bleiben,
    wie sie sind.
  - **Vertrauen und Abschottung:** Nur ein Mensch startet die Suche, und vorher gilt `trust::check`
    wie vor einem Agenten. In alten Ständen startet nie ein Agent, deshalb werden deren
    Agenten-Einstellungen nie geladen. Einrichtung und Prüfbefehl laufen über `sandbox::command` mit
    Zeitlimit und Anhalten, Installationsskripte aus npm-Paketen sind ausgeschaltet. Ausnahmen, die
    für das Projekt gelten (Schutz aus, weitere Ordner), gelten für alte Stände nicht.
  - **So wird gesucht:** Zuerst muss der Befehl im aktuellen Commit scheitern. Den guten Stand nennt
    der Mensch, oder DEVwerft geht in wachsenden Schritten zurück. Danach halbiert `git rev-list
    --bisect-all` die Verdächtigen. Stände, die sich nicht prüfen lassen, werden übersprungen, dann
    ist das Ergebnis notfalls eine Auswahl. Der Fund und sein Vorgänger werden ein zweites Mal
    geprüft. Kommt etwas anderes heraus, sagt DEVwerft das.
  - **Die App findet, der Agent erklärt:** Der Agent bekommt erst danach den Commit, die Änderung und
    die Ausgabe, in einer freien Sitzung im Projekt. Texte aus Commits und Ausgaben gehen durch `foreign`.
- **Verworfen:**
  - *`git bisect` im Projektordner:* wechselt den Stand unter den Händen des Menschen und verlangt,
    dass alles gesichert ist.
  - *Git-Arbeitskopie wie bei parallelen Agenten:* Sie teilt sich `.git` mit dem Projekt. Alter Code
    könnte dort Hooks oder Branches ändern, und die Liste der Arbeitskopien enthielte Unerwartetes.
  - *Der Agent sucht selbst:* kostet je Schritt Geld und ist weniger verlässlich als ein Befehl.
- **Grenzen:**
  - Es braucht einen Befehl, der den Fehler zeigt. Von Hand „gut“ oder „schlecht“ sagen geht nicht.
  - Prüfungen, die selbst Git oder den Verlauf brauchen, scheitern in alten Ständen. Submodule sind leer.
  - Wo die Abschottung fehlt oder nur teilweise greift (Windows), schützt der eigene Ordner nur vor
    Versehen, nicht vor bösartigem Code. Das Formular weist darauf hin.
  - Alte Stände bekommen keinen eigenen Port. Läuft das Projekt gerade, kann eine Prüfung daran scheitern.
  - Das Ergebnis geht mit dem Beenden der App verloren. Reste räumt der nächste Start weg.
  - Der Verlauf zeigt Branches und Tags, nicht den Stash.
