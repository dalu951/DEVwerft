# ADR-0017: Lücken bei den Git-Diensten schließen und Roadmaps im Vorlagenformat austauschen

- **Status:** angenommen (2026-12-18)
- **Kontext:** Repo-Pflege und Roadmap liefen bisher voll nur mit GitHub, Gitea und GitLab.
  Bitbucket und Azure DevOps meldeten bei Triage und Release-Seiten „nicht unterstützt“,
  Bitbucket Data Center ließ sich gar nicht verbinden, der Roadmap-Abgleich sah offene Pull
  Requests nie (die Oberfläche gab keine mit), und eine bestehende Roadmap-Seite im bewährten
  Vorlagenformat ließ sich weder übernehmen noch erzeugen.
- **Entscheidung:**
  - **Bitbucket Cloud:** Issues hat Atlassian im August 2026 abgeschaltet, Labels gab es nie. Die
    Triage sortiert daher offene Pull Requests; Schließen heißt Kommentar und Ablehnen
    (`decline`). `Forge::supports_labels()` meldet, dass es keine Label-Vorschläge gibt.
  - **Azure DevOps:** Issues sind Work Items des Projekts. Die Triage holt offene Work Items per
    WIQL (Zustände Done, Closed, Removed, Resolved, Completed ausgenommen) und aktive Pull
    Requests. Labels sind PR-Labels bzw. Work-Item-Tags (JSON-Patch). Schließen setzt bei Work
    Items den ersten Zustand der Kategorie „Completed“ des Typs, bei Pull Requests „abandoned“.
  - **Bitbucket Data Center** ist ein eigener Dienst (`bitbucket-server`): Adresse der Instanz
    (auch mit Kontextpfad), Benutzername und HTTP-Zugangstoken (Bearer). Repositories heißen
    `PROJEKT/repo` bzw. `~nutzer/repo`; Remotes `…/scm/projekt/repo.git` und SSH werden
    zugeordnet. Pushen nutzt Benutzername und Token. Issues und Labels gibt es nicht (Jira).
  - **Release-Seiten** gibt es bei Bitbucket und Azure DevOps nicht. `create_release` prüft dort,
    dass der Tag beim Dienst angekommen ist, und gibt die Adresse des Tags zurück. Die Notizen
    stehen bereits in der Nachricht des annotierten Tags.
  - Die Repo-Pflege ordnet Remotes jetzt über dieselbe Logik zu wie der geführte Ablauf
    (`flow::repo_for_account`), damit auch Azure-Pfade (`org/projekt/_git/repo`) stimmen.
  - **Roadmap-Abgleich mit offenen PRs:** `roadmap_refresh` fragt ohne mitgegebene PRs selbst den
    verbundenen Dienst von `origin`. Klappt das nicht, läuft der Abgleich nur mit Git, und die
    Oberfläche nennt den Grund.
  - **Vorlagenformat:** `roadmap::import_template` liest eine Roadmap-Seite (Datenblock
    `roadmap-data`) oder reines JSON, `export_template_html/json` schreiben sie. Zeiträume der
    Vorlage werden feste Termine; die Arbeitstage einer Phase verteilen sich gleichmäßig auf ihre
    Aufgaben; `~~…~~` heißt erledigt. Abschnitte, die Devwerft nicht auswertet (z. B. ein
    Datenmodell), bleiben in `Roadmap::presentation` und kommen beim Export zurück. Ein Import
    ersetzt die Roadmap, die bisherige bleibt für „Rückgängig“. Der mitgelieferte Darsteller lädt
    keine externen Schriften.
- **Konsequenzen:** Alle Dienste können Triage und Releases. Ein Import ist nicht ganz verlustfrei:
  freie Risiko-Einstufungen („entfallen“) werden „niedrig“ mit Vermerk, und zwei Schlüssel für
  „nicht geplant“ fallen beim Export auf einen zusammen. Der Import meldet das als Hinweis.
