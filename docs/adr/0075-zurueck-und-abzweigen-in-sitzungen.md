# ADR-0075: Zurück und abzweigen in jeder Sitzung

- **Status:** angenommen (2026-12-23), ergänzt ADR-0018, ADR-0045, ADR-0066 und ADR-0070
- **Kontext:** Gesicherte Stände gab es nur in „Mein Produkt“ (ADR-0039, ADR-0069). In der freien
  Sitzung blieb nach einem missglückten Auftrag nur, von Hand aufzuräumen. Ungesicherte eigene
  Änderungen lagen dabei mit denen des Agenten in einem Topf.
- **Entscheidung:**
  - **Ein Stand vor jedem Auftrag (`checkpoint`):** Bevor der Agent startet, auch aus der
    Warteschlange, hält DEVwerft alle Dateien fest, neue und ungesicherte eingeschlossen. Jeder Ordner
    hat dafür ein eigenes Bare-Repository im Datenordner der App. Das Projekt merkt nichts davon: kein
    Commit, kein Verweis, kein veränderter Index. Agenten kommen an den Ordner nicht heran.
  - **Byte für Byte:** Filter, Zeilenenden und Git LFS sind für die Stände abgeschaltet. Nach dem
    Zurücksetzen vergleicht DEVwerft die Dateien noch einmal mit dem Stand.
  - **Nur Dateien gehen zurück.** Branch und Commits bleiben, der Verlauf der Sitzung auch. Was
    bereitgestellt war und zurückgenommen wird, verlässt die Bereitstellung, sonst käme es mit dem
    nächsten Commit wieder.
  - **Nichts geht verloren:** Vor dem Zurücksetzen entsteht ein Stand von jetzt, „Rückgängig“ holt ihn
    zurück. Eine Datei, die überschrieben würde und nicht in diesen Stand passt, hält alles an.
    Ignoriertes bleibt liegen, auch wenn es zwischendurch nicht ignoriert war. Scheitert ein Schritt,
    kommen die Dateien von eben wieder.
  - **Der Mensch sieht es vorher:** jede Datei, die sich ändert, Commits seitdem, ein anderer Branch.
  - **Der Agent erfährt es:** Mit dem nächsten Auftrag bekommt er einen Hinweis, denn in seiner
    Unterhaltung stehen noch die alten Dateien. Zurückgenommene Aufträge zählen in keiner Kurzfassung
    mehr (`SessionRecord::standing`).
  - **Abzweigen mit Kurzfassung:** Eine neue Sitzung bekommt die prüfbare Kurzfassung aus ADR-0066, aber
    nur bis zur gewählten Stelle. Am Ende steht der damalige Auftrag, damit man ihn anders stellen
    kann. Das geht mit allen Agenten gleich.
  - **Aufräumen:** Stände gehen mit ihrer Sitzung, wenn sie im Papierkorb endgültig gelöscht wird. Je
    Ordner bleiben höchstens 300.
- **Verworfen:**
  - *Versteckte Verweise im Repository des Projekts:* `git push --mirror` nähme sie mit, und ein Agent
    könnte sie ändern.
  - *Git-Stash:* Er verändert Dateien und Index beim Anlegen und erscheint in der Liste des Nutzers.
  - *Die Sicherung (ADR-0042) mitnutzen:* Sie dünnt nach Tagen aus und kann auf einem Laufwerk liegen,
    das gerade fehlt. Die Bausteine zum Einlesen der Dateien sind dieselben.
  - *Nur die Änderungen des Agenten zurücknehmen:* Haben beide dieselbe Stelle bearbeitet, wäre das
    Ergebnis ein Stand, den es nie gab.
  - *Die Unterhaltung beim Agenten selbst teilen:* Das kann höchstens ein Teil der Agenten, nicht alle
    ab einer beliebigen Stelle, und der Mensch sähe nicht, was mitgeht.
- **Nachweis:** In der echten App unter Linux mit echtem Claude Code und nachgestelltem Modell: drei
  Aufträge, dazwischen eigene Änderungen, jeder Stand genau wiederhergestellt, auch aus der
  Warteschlange, rückgängig gemacht und abgezweigt. 20.000 Dateien (80 MB): 0,8 s für den ersten Stand,
  danach 0,1 s.
- **Folgen und Grenzen:**
  - Nicht enthalten sind ignorierte Dateien, eigene Repositories und Submodule im Projekt sowie lose
    Dateien über 100 MB. Eine Datenbank außerhalb des Projekts geht auch nicht mit zurück.
  - Gibt es nur in Git-Projekten und nur in der freien Sitzung, seit ADR-0078 auch für Aufträge
    vom Handy. „Parallel“ und „Feature bauen“ haben keine Stände, mit „Sofort sagen“ Gesagtes hat
    keinen eigenen.
  - Ist eine Datei teilweise bereitgestellt, bleibt die bereitgestellte Fassung stehen.
  - Von den Rechten einer Datei kommt nur zurück, ob sie ausführbar ist.
  - Die Stände sind nicht verschlüsselt und belegen beim ersten Mal so viel Platz wie das Projekt,
    gepackt.
  - Unter Windows und macOS nicht in der App geprüft. Unter Windows sind sie nicht vor Agenten
    geschützt (ADR-0043).
