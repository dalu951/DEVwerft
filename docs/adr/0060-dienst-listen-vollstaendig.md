# ADR-0060: Listen der Git-Dienste vollständig laden und auf die Dienste Rücksicht nehmen

- **Status:** angenommen (2026-12-23)
- **Kontext:** Jeder Adapter lud genau eine Seite, meist 50 Einträge. Alles dahinter fehlte ohne
  Hinweis, auch CI-Prüfungen und Kommentare. Als Ratenlimit galt nur Status 429, GitHub meldet es
  aber meist mit 403. Dazu hat Bitbucket Cloud die Liste über alle Workspaces
  (`GET /2.0/repositories`) am 14. April 2026 abgeschaltet
  ([Atlassian](https://community.developer.atlassian.com/t/bitbucket-cloud-announcing-end-of-life-for-cross-workspace-apis-timeline-next-steps-and-instructions-for-connect-apps/99972)).
- **Entscheidung:**
  - **Blättern je Dienst, Einsammeln gemeinsam** (`forge/paging.rs`):

    | Dienst | Nächste Seite |
    |---|---|
    | GitHub, Gitea, GitLab | `page`, solange der `Link`-Header eine nächste nennt |
    | Bitbucket Cloud | Adresse in `next`, Repositories je Workspace aus `/user/workspaces` |
    | Bitbucket Data Center | `nextPageStart` |
    | Azure DevOps | `$skip`, Work Items in Paketen zu 200 |

  - **Obergrenze statt endlos:** 1.000 Einträge, auf Wunsch in Schritten bis 10.000. Fehlt etwas,
    trägt `Listing::truncated` das bis in die Oberfläche. Dort steht dann ein Hinweis.
  - **Suche in der App:** Kein Dienst sucht in Repositories und Pull Requests gleich, GitHub liefert
    über seine Suche zum Beispiel keine Branches. Gesucht wird deshalb in den geladenen Einträgen.
  - **Adressen aus Antworten** benutzt die App nur, wenn sie zur API des Kontos gehören. Sonst
    bekäme ein fremder Server das Token.
  - **Wartezeiten einhalten** (`forge/limits.rs`, `forge/polite.rs`): Bis 5 Sekunden wartet die App
    still. Dauert es länger, nennt die Meldung die Uhrzeit, und bis dahin geht für dieses Konto keine
    Anfrage mehr hinaus, auch nicht aus dem Hintergrund. GitHub droht sonst mit Ausschluss
    ([GitHub](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)).
  - **Unveränderte Antworten** kommen über `ETag` und Status 304 aus dem Arbeitsspeicher
    (höchstens 32 MB). Der Dienst wird dafür immer gefragt, veraltet ist also nichts. Tokens stehen
    dort nur als Prüfsumme, auf die Festplatte kommt nichts.
- **Regel für neuen Code:** Aufrufe an Git-Dienste laufen über `PoliteClient`, nicht über
  `UreqClient`. Neue Listen laden über `Rest::numbered`, `linked`, `started` oder `skipped`.
- **Folgen und Grenzen:**
  - Bitbucket-Tokens brauchen zusätzlich `read:workspace:bitbucket`. Fehlt es, sagt die Meldung das.
  - Bitbucket Cloud nennt bei einem Ratenlimit keine Uhrzeit. Dann steht in der Meldung, dass sie
    unbekannt ist.
  - Reviews, Roadmap-Abgleich, Autopilot und die Issue-Auswahl im Ablauf arbeiten mit den ersten
    1.000 offenen Einträgen und zeigen keinen Hinweis, wenn es mehr sind.
  - Geprüft gegen nachgestellte Dienste, nicht gegen echte Konten mit so vielen Einträgen.
