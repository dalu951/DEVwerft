# ADR-0088: Gespräche in Pull Requests abarbeiten

- **Status:** angenommen (2026-12-24), ergänzt ADR-0018 (eingehende PRs) und ADR-0034 (PR-Details)
- **Kontext:** Zeilenkommentare setzte die App nur bei GitHub, sonst landete alles in einem
  Sammelkommentar. Was andere anmerkten, konnte sie bei keinem Dienst lesen, beantworten oder auflösen.
  Für einen fehlgeschlagenen CI-Lauf musste man auf die Seite des Dienstes.
- **Entscheidung:**
  - **Ein Trait für Gespräche:** `forge::Talks` gehört zu jedem Dienst: Prüfung mit Zeilen senden,
    Gespräche laden, antworten, auflösen, CI neu starten. Jeder Dienst hat dafür eine eigene Datei in
    `forge/talks`. GitHub braucht für Gespräche GraphQL, die übrigen REST.
  - **Zeilen aus dem lokalen Diff:** `talks::place` ordnet Befunde über den geholten Stand ein. Was
    außerhalb der gezeigten Zeilen liegt, steht nur in der Übersicht. Hat sich der Pull Request seit der
    Prüfung bewegt, geht nur die Übersicht hinaus, denn sonst träfe der Kommentar die falsche Zeile.
  - **Eigene Kopie:** Der Agent arbeitet in einer Arbeitskopie auf dem Stand des Pull Requests, ohne
    `.env` und ohne Einrichtungsbefehl. Kommentare bekommt er nur über `foreign`, als Daten.
    Prüfungen laufen danach abgeschottet: Ein Mensch hat den Lauf gestartet und die Kommentare
    ausgewählt, und der Branch liegt im eigenen Repository.
  - **Nichts ungefragt:** Der Durchgang endet mit einem lokalen Commit und Entwürfen. Erst „Freigeben und
    senden“ überträgt den Commit, schreibt die Antworten und löst auf, in dieser Reihenfolge. Nach jedem
    Schritt wird der Stand gespeichert, damit ein zweiter Versuch nichts doppelt sendet.
  - **Zugangsdaten** in den Änderungen sperren das Senden. Andere rote Prüfungen warnen nur.
  - **Ablage:** `.git/devwerft/talks.json`, höchstens 30 Gespräche je Durchgang. „Wartet auf dich“ zeigt
    Durchgänge, deren Antworten auf die Freigabe warten.
- **Verworfen:**
  - *Antworten sofort senden:* Sie stehen unter dem Namen des Nutzers.
  - *Forks bearbeiten:* Dorthin lässt sich nicht verlässlich übertragen, und ihr Code ist fremd. Selbst
    antworten geht trotzdem.
  - *Befunde ohne passende Zeile an die nächste Zeile hängen:* Das führt in die Irre.
- **Unterschiede der Dienste:**

  | Dienst | Zeilen | Auflösen | CI neu starten |
  |---|---|---|---|
  | GitHub | ja | ja | ja |
  | GitLab | ja | ja | ja |
  | Gitea, Forgejo | ja | nur neuere Versionen | nur neuere Versionen |
  | Bitbucket Cloud | ja | ja | startet eine neue Pipeline für denselben Stand |
  | Bitbucket Data Center | ja | ja | nein, die CI läuft dort außerhalb |
  | Azure DevOps | ja | ja | ja |

- **Grenzen:**
  - Fehlen in der Kopie installierte Pakete (Node ohne `node_modules`), laufen die Tests dort nicht. Das
    steht dann als „nicht gelaufen“ da. Eine Einrichtung wie bei parallelen Agenten kann folgen.
  - Geprüft gegen nachgebaute Dienste nach ihrer Dokumentation, nicht mit echten Konten.
  - Bei älteren Gitea-Versionen erscheint eine Antwort als allgemeiner Kommentar mit Zitat.
  - Scheitert das Übertragen, weil jemand inzwischen auf den Branch geschrieben hat, braucht es einen
    neuen Durchgang.
