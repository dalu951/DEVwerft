# Releases bauen und veröffentlichen

DEVwerft wird über `.github/workflows/release.yml` gebaut, signiert und als GitHub-Release
veröffentlicht. Installierte Apps finden neue Versionen selbst (ADR-0020).

## Ablauf

1. Version anheben und Tag setzen, am einfachsten in DEVwerft unter **Repo-Pflege → Release
   vorbereiten** (hebt `package.json`, `Cargo.toml` und `tauri.conf.json` an und setzt `vX.Y.Z`).
2. Tag pushen. Der Workflow baut macOS, Windows und Linux, lädt alles in ein Release-Entwurf und
   veröffentlicht ihn, sobald alle drei fertig sind. Erst dann sehen installierte Apps das Update.
3. Probelauf ohne Veröffentlichung: Actions → Release → „Run workflow“ mit `dry_run`. Die Pakete
   liegen dann als Artefakte am Lauf.

Den Text der Release-Seite baut `scripts/release-notes.mjs` aus dem Abschnitt der Version in
`CHANGELOG.md`. Fehlt der Abschnitt, bricht der Lauf vor dem Bauen ab. Dazu kommen die Hinweise, was
nicht signiert ist und ob die Version Updates selbst findet.

### Das erste Release (0.1.0)

Die Version steht schon überall auf 0.1.0, „Release vorbereiten“ ist dafür nicht nötig:

1. **Schlüssel für Updates zuerst:** Die drei Secrets unter „Auto-Update“ eintragen. Wer eine Version
   ohne sie installiert, bekommt nie automatische Updates und muss einmal von Hand neu installieren.
2. Entscheiden, wohin die Downloads gehen: Repo öffentlich, oder `RELEASE_REPO` (siehe unten).
3. Ist das Repo öffentlich: Settings → Code security → „Private vulnerability reporting“ einschalten,
   sonst führt der Weg aus `SECURITY.md` ins Leere.
4. Probelauf mit `dry_run`, Pakete auf Windows, macOS und Linux einmal installieren und starten.
5. In `CHANGELOG.md` „in Vorbereitung“ durch das Datum ersetzen, dann `v0.1.0` setzen und pushen.

Fehlen Secrets, wird trotzdem gebaut, nur unsigniert bzw. ohne Updater. Die Zusammenfassung des
Laufs zeigt je Plattform, was signiert wurde.

## Secrets (Settings → Secrets and variables → Actions)

### Auto-Update (Pflicht für Updates)

| Secret | Inhalt |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Inhalt der Datei `devwerft.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Passwort des Schlüssels |
| `TAURI_UPDATER_PUBKEY` | Inhalt der Datei `devwerft.key.pub` |

Erzeugen, einmalig und lokal: `npx tauri signer generate -w ~/.tauri/devwerft.key`.
Den privaten Schlüssel sicher aufheben (z. B. im Passwortmanager). Geht er verloren, nehmen
bestehende Installationen keine Updates mehr an.

### macOS (Signieren und Notarisieren)

| Secret | Inhalt |
| --- | --- |
| `APPLE_CERTIFICATE` | „Developer ID Application“-Zertifikat als .p12, base64 (`base64 -i cert.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | Passwort beim Export der .p12 |
| `APPLE_API_KEY` | Key ID des App-Store-Connect-API-Schlüssels |
| `APPLE_API_ISSUER` | Issuer ID (App Store Connect → Benutzer und Zugriff → Integrationen) |
| `APPLE_API_PRIVATE_KEY` | Inhalt der Datei `AuthKey_XXXX.p8` |

Ohne Zertifikat wird ad-hoc signiert: Die App startet, Gatekeeper fragt aber beim ersten Öffnen.

### Windows (eine der beiden Varianten)

Azure Artifact Signing (empfohlen):

| Art | Name | Inhalt |
| --- | --- | --- |
| Secret | `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_TENANT_ID` | App-Registrierung mit der Rolle „Artifact Signing Certificate Profile Signer“ |
| Variable | `AZURE_SIGNING_ENDPOINT` | z. B. `https://weu.codesigning.azure.net` |
| Variable | `AZURE_SIGNING_ACCOUNT` | Name des Signing-Kontos |
| Variable | `AZURE_CERT_PROFILE` | Name des Zertifikatprofils |

Oder ein Zertifikat als Datei:

| Secret | Inhalt |
| --- | --- |
| `WINDOWS_CERTIFICATE` | .pfx, base64 |
| `WINDOWS_CERTIFICATE_PASSWORD` | Passwort der .pfx |

### iOS-Begleiter (TestFlight, `.github/workflows/ios-release.yml`)

Nutzt dieselben `APPLE_API_KEY`, `APPLE_API_ISSUER` und `APPLE_API_PRIVATE_KEY` (der Schlüssel
braucht die Rolle „App Manager“) und zusätzlich:

| Secret | Inhalt |
| --- | --- |
| `APPLE_DEVELOPMENT_TEAM` | Team ID (developer.apple.com → Membership) |

Vorher in App Store Connect eine App mit der Bundle ID `dev.devwerft.begleiter` anlegen.

### Wohin die Releases gehen (optional)

| Art | Name | Inhalt |
| --- | --- | --- |
| Variable | `RELEASE_REPO` | z. B. `dalu951/devwerft-releases`. Nötig, solange das Quell-Repo privat ist, denn Updates brauchen öffentlich abrufbare Dateien. |
| Secret | `RELEASE_TOKEN` | Fine-grained Token mit „Contents: Read and write“ auf `RELEASE_REPO` |
| Variable | `UPDATER_ENDPOINT` | Eigene Adresse der `latest.json` statt GitHub (muss https sein) |

## Hinweise zu CI-Runnern & Mobile

- **GitHub-Actions-Kontingent (`runner_id: 0`):** Schlagen Jobs im privaten Repo nach wenigen
  Sekunden ohne gestartete Schritte (`steps: []`) fehl, ist das Actions-Minutenkontingent erschöpft
  oder gesperrt. Dann lokal gegen dieselben Befehle wie `.github/workflows/ci.yml` prüfen oder
  einen Self-Hosted-Runner anbinden. Alle Workflows nutzen `Swatinem/rust-cache`, `concurrency` und
  SHA-gepinnte Actions, um Verbrauch und Lieferkettenrisiko gering zu halten.
- **Versionen:** Desktop-Release-Tags prüfen gegen `src-tauri/tauri.conf.json`; weicht
  `mobile/src-tauri/tauri.conf.json` ab, gibt `scripts/release-config.mjs` einen Hinweis aus.
- **Android-Release:** `.github/workflows/mobile.yml` baut aktuell Debug-APKs; ein signierter
  Play-/Release-Build folgt erst mit Android-Release-Keystore.
