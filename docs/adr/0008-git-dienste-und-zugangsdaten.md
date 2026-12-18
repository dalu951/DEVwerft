# ADR-0008: Git-Dienste über eine gemeinsame Schnittstelle, Tokens im Schlüsselbund

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft soll alle verbreiteten Git-Dienste anbinden (GitHub, Gitea/Forgejo, GitLab,
  Bitbucket, Azure DevOps …), auch selbst gehostete Instanzen. Zugangsdaten dürfen das Gerät nicht
  verlassen und nicht im Klartext auf der Platte liegen.
- **Optionen:** je Dienst eine fertige SDK-Crate (octocrab, gitea-sdk …) · eigene schlanke
  REST-Adapter hinter einem Trait · Git-Credential-Helper mitbenutzen
- **Entscheidung:** Trait `Forge` (Nutzer, Repositories, Pull Requests lesen und anlegen) mit
  eigenen REST-Adaptern. GitHub und GitHub Enterprise (`/api/v3`) sowie Gitea und Forgejo
  (`/api/v1`, gleiche API) teilen sich einen Adapter mit Dialekt-Unterschieden. HTTP läuft über
  einen austauschbaren `HttpClient` (ureq 3, rustls, Zertifikate des Betriebssystems, 30 s
  Timeout), damit alles ohne Netz testbar ist. Nur `https://` ist erlaubt, `http://` nur für
  `localhost`. Konten (ohne Token) liegen als JSON im App-Konfigurationsordner, das Token im
  Schlüsselbund des Systems (keyring: macOS Keychain, Windows Credential Manager, Secret Service).
  Ein Token wird vor dem Speichern mit einem Abruf des Nutzers geprüft.
- **Folgen:** Keine schweren SDK-Abhängigkeiten, ein Adapter je API-Familie. GitLab und Bitbucket
  kommen als weitere Dialekte bzw. Adapter dazu. Ohne entsperrten Schlüsselbund kann kein Konto
  verbunden werden; die Oberfläche sagt das verständlich. OAuth-Anmeldung im Browser folgt später,
  zunächst persönliche Zugangstokens.

## Nachtrag 2026-12-18: GitLab und Bitbucket

- **GitLab** (gitlab.com und selbst gehostet, API v4) als eigener Adapter. Projekte können in
  verschachtelten Gruppen liegen (`gruppe/unter/projekt`), deshalb sind dort mehr als zwei
  Pfadteile erlaubt; der Pfad wird als URL-kodierte Projekt-ID gesendet. Merge Requests werden auf
  die gemeinsamen Pull-Request-Typen abgebildet, die Oberfläche nennt sie trotzdem „Merge Requests“.
- **Bitbucket Cloud** (API 2.0) mit Atlassian-API-Token und der E-Mail-Adresse des Kontos über
  HTTP Basic, weil App-Passwörter abgeschaltet sind. Die E-Mail liegt im Konto (`username`), das
  Token im Schlüsselbund. Bitbucket Data Center hat eine andere API und folgt später.
- Gemeinsamer REST-Transport (`rest.rs`) mit einheitlicher Fehlerbehandlung; Status
  `opened`/`OPEN`, `merged`/`MERGED` usw. werden zu `open`, `merged`, `closed` vereinheitlicht.
  HTTP 429 wird als verständlicher Hinweis auf Ratenbegrenzung gemeldet.
- Nächster Anbieter: Azure DevOps.

## Nachtrag 2026-12-18: Azure DevOps

- **Azure DevOps** (Services unter `dev.azure.com/<organisation>` und Azure DevOps Server mit
  Collection-URL), REST-API 7.1, PAT über HTTP Basic mit leerem Benutzernamen. Die Adresse der
  Organisation ist Pflicht. Repositories heißen `Projekt/Repository`; Namen dürfen Leerzeichen
  enthalten und werden prozentkodiert, Pfad- und Steuerzeichen werden abgelehnt.
- Ein ungültiges Token beantwortet Azure mit 203 und einer HTML-Anmeldeseite; das wird wie 401 als
  abgelehnte Anmeldung gemeldet. Die Prüfung nutzt `/_apis/connectionData`; ein anonymer Nutzer
  ohne Konto gilt ebenfalls als abgelehnt.
