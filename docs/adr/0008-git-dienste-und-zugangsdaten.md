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
