# Releases bauen und veröffentlichen

DEVwerft wird über `.github/workflows/release.yml` gebaut, signiert und als GitHub-Release
veröffentlicht. Installierte Apps finden neue Versionen selbst (ADR-0020).

## Ablauf

1. Version anheben und Tag setzen, am einfachsten in DEVwerft unter **Repo-Pflege → Release
   vorbereiten** (hebt `package.json`, `Cargo.toml` und `tauri.conf.json` an und setzt `vX.Y.Z`).
2. Tag pushen. Der Workflow baut macOS, Windows und Linux, signiert die Updates, legt alles in einen
   Release-Entwurf und veröffentlicht ihn, sobald auch die Nachweise fertig sind. Erst dann sehen
   installierte Apps das Update.
3. Probelauf ohne Veröffentlichung: Actions → Release → „Run workflow“ mit `dry_run`. Die Pakete
   liegen dann als Artefakte am Lauf.

Den Text der Release-Seite baut `scripts/release-notes.mjs` aus dem Abschnitt der Version in
`CHANGELOG.md`. Fehlt der Abschnitt, bricht der Lauf vor dem Bauen ab. Dazu kommen die Hinweise, was
nicht signiert ist und ob die Version Updates selbst findet.

### Nachweise

Jedes Release bekommt `SHA256SUMS`, eine Stückliste und einen Herkunftsnachweis
([ADR-0092](adr/0092-schwachstellen-und-nachweise.md)). Geprüft werden sie nach
[dieser Anleitung](nachweise.md). Secrets braucht es dafür nicht. Im Probelauf liegen sie im Artefakt
`nachweise`, dort mit `--source-ref refs/heads/main` prüfen. Den Herkunftsnachweis gibt es nur von `main`
und Tags, weil er dauerhaft öffentlich ist. Scheitert einer der Jobs, bleibt der
Entwurf unsichtbar:

- „stammt nicht aus diesem Lauf“: Auf der Release-Seite liegt eine Datei, die kein Bau-Job abgelegt hat.
  Erst klären, woher sie kommt, dann den Entwurf löschen und alle Jobs neu starten.
- „Die Signatur …“ im Job `sign`: Eine Signatur fehlt oder passt nicht zum öffentlichen Schlüssel, zum Paket
  oder zur Version. Installierte Apps würden das Update ablehnen. Meist gehören die Secrets
  `TAURI_SIGNING_PRIVATE_KEY` und `TAURI_UPDATER_PUBKEY` nicht zusammen.
- „HTTP 504“ im Job `proof`: GitHub hat beim Hochladen nicht rechtzeitig geantwortet. Die fehlgeschlagenen
  Jobs neu starten, angefangene Dateien ersetzt das Skript.
- „Nicht erfasst“ im Job `bom`: Ein Paket fehlt in der Stückliste, meist eine Abhängigkeit direkt aus Git.

Wird eine Lücke gemeldet, gilt der [Ablaufplan für Schwachstellen](schwachstellen.md).

### Vor dem Tag

1. In `CHANGELOG.md` „in Vorbereitung“ durch das Datum ersetzen. Der Abschnitt wird zum Text der
   Release-Seite.
2. Geprüfte Agentenversionen auffrischen: `node scripts/agent-watch.mjs --add` (Linux oder macOS,
   Node.js ab 24) und `checked-versions.json` einchecken. Offene Issues mit dem Label
   `agentenversion` vorher beheben.
3. Bei Änderungen an Workflow oder Paketen: Probelauf mit `dry_run`, Pakete einmal starten.
4. Nach dem Tag Neues nur noch in den nächsten Abschnitt schreiben, auch bei älteren Branches.

Die Pakete für Windows und macOS probiert der Lauf selbst aus: installieren, öffnen, entfernen
(ADR-0106). Der Job `update` lässt außerdem die zuletzt abgelegte Fassung sich selbst auf die neue
aktualisieren und prüft danach ihre Daten, unter Linux und Windows (ADR-0105). Der echte Update-Kanal
bleibt dabei unberührt. Scheitert eins davon, entsteht kein Release.

### Nach dem Release

Den Datenordner der neuen Fassung ablegen (ADR-0105), damit künftige Fassungen beweisen, dass sie ihn
noch lesen. Unter Linux, mit dem `.deb` von der Release-Seite:

```bash
dpkg -x Devwerft_X.Y.Z_amd64.deb /tmp/alt
cargo build -p devwerft-link --example begleiter
DEVWERFT_BEGLEITER=$PWD/target/debug/examples/begleiter DEVWERFT_APP=/tmp/alt/usr/bin/devwerft \
  node e2e/altdaten/fuellen.mjs X.Y.Z
```

Hat die Fassung neue Bereiche mit eigenen Daten, `fuellen.mjs` und `pruefen.mjs` vorher erweitern. Den
Ordner `e2e/altdaten/X.Y.Z` in denselben Pull Request wie den nächsten Versionssprung aufnehmen:
`scripts/old-data.test.mjs` schlägt fehl, sobald eine ältere Fassung aus `CHANGELOG.md` keinen hat. Wurde
sie nie veröffentlicht, gehört sie dort in die Liste der Ausnahmen.

Fehlen Secrets, wird trotzdem gebaut, nur unsigniert bzw. ohne Updater. Die Zusammenfassung des
Laufs zeigt je Plattform, was signiert wurde. Findet GitHub keinen macOS-Rechner, genügt es, die
fehlgeschlagenen Jobs neu zu starten: Der Entwurf bleibt bis dahin unsichtbar.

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

Den privaten Schlüssel und sein Passwort bekommt im Workflow nur der Job `sign`, der nichts baut und
keine Skripte fremder Pakete ausführt ([ADR-0097](adr/0097-signieren-getrennt-vom-bauen.md)). Beim Bauen
gilt ein Wegwerfschlüssel, dessen Signaturen niemand bekommt. Secrets stehen in allen Workflows nur an
einzelnen Schritten, `scripts/workflow-secrets.test.mjs` prüft beides.

Die ECC-Prüfung an Pull Requests meldet „Environment variable with secret exposed“ für `release.yml`,
`ios-release.yml` und `mirror.yml`, ohne Zeile. Das ist nach allem, was sich prüfen ließ, ein Fehlalarm:
In `mirror.yml` steht nur ein einziges Secret, und zwar wie von GitHub empfohlen am Schritt, der es braucht.

### macOS (Signieren und Notarisieren)

| Secret | Inhalt |
| --- | --- |
| `APPLE_CERTIFICATE` | „Developer ID Application“-Zertifikat als .p12, base64 (`base64 -i cert.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | Passwort beim Export der .p12 |
| `APPLE_API_KEY` | Key ID des App-Store-Connect-API-Schlüssels |
| `APPLE_API_ISSUER` | Issuer ID (App Store Connect → Benutzer und Zugriff → Integrationen) |
| `APPLE_API_PRIVATE_KEY` | Inhalt der Datei `AuthKey_XXXX.p8` |

Ohne Zertifikat wird ad-hoc signiert: Die App startet, Gatekeeper fragt aber beim ersten Öffnen.

### Windows

Zurzeit unsigniert. Geplant ist SignPath, die Gründe und Kosten aller Wege stehen in
[ADR-0054](adr/0054-windows-signierung.md), die Regeln in der
[Code signing policy](code-signing-policy.md). Die SignPath-Anbindung kommt in den Workflow, sobald das
Projekt dort aufgenommen ist.

Eingebaut sind zwei andere Varianten. Sie greifen, sobald ihre Secrets gesetzt sind.

Azure Artifact Signing (rund 10 $ im Monat), in der EU für Organisationen. Privatpersonen werden nur in
den USA und Kanada angenommen. Für Gewerbetreibende ist es ein möglicher Weg, aber kein sicherer:
Einzelunternehmer sollen sich als „Organization → Public“ prüfen lassen, eine
[Zusage gibt Microsoft nicht](https://learn.microsoft.com/en-us/answers/questions/6074190/artifact-signing-for-a-sole-proprietor-in-germany),
und genannt werden
[mindestens drei Jahre Steuerhistorie](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview).
Die Warnung verschwindet auch damit erst mit der Zeit.

| Art | Name | Inhalt |
| --- | --- | --- |
| Secret | `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_TENANT_ID` | App-Registrierung mit der Rolle „Artifact Signing Certificate Profile Signer“ |
| Variable | `AZURE_SIGNING_ENDPOINT` | z. B. `https://weu.codesigning.azure.net` |
| Variable | `AZURE_SIGNING_ACCOUNT` | Name des Signing-Kontos |
| Variable | `AZURE_CERT_PROFILE` | Name des Zertifikatprofils |

Oder ein Zertifikat als Datei. Neue Zertifikate gibt es seit Juni 2023 nur noch auf Hardware oder in
der Cloud, das hilft also nur mit einem älteren .pfx:

| Secret | Inhalt |
| --- | --- |
| `WINDOWS_CERTIFICATE` | .pfx, base64 |
| `WINDOWS_CERTIFICATE_PASSWORD` | Passwort der .pfx |

### Microsoft Store

`.github/workflows/store.yml` baut bei jedem Tag und von Hand das Artefakt `DEVwerft-Store` mit
`DEVwerft.msix` und startet es einmal unter Windows. Signiert wird es erst von Microsoft, für den
direkten Download taugt es nicht. Einreichen geht nur von Hand im
[Partner Center](https://partner.microsoft.com/dashboard).

Die Werte stehen dort nach dem Reservieren des Namens unter „Product identity“. Ohne sie entsteht ein
Testpaket, das der Store nicht annimmt:

| Art | Name | Inhalt |
| --- | --- | --- |
| Variable | `STORE_IDENTITY_NAME` | Package/Identity/Name |
| Variable | `STORE_PUBLISHER` | Package/Identity/Publisher, beginnt mit `CN=` |
| Variable | `STORE_PUBLISHER_NAME` | Package/Properties/PublisherDisplayName |

Bei der Einreichung angeben:

- Am Anfang der Beschreibung: DEVwerft braucht einen Coding-Agenten eines anderen Herstellers, etwa
  Claude Code (Richtlinie 10.2.4).
- Live erzeugte KI-Inhalte, in der Beschreibung und im Formular (11.16). Gemeldet werden sie über
  „Einrichtung“, „KI-Antwort melden“.
- Begründung für `runFullTrust`: Desktop-Programm, das Entwicklerwerkzeuge des Nutzers startet.
- Begründung für `unvirtualizedResources`: Diese Werkzeuge installieren Programme und Einstellungen,
  die auch außerhalb von DEVwerft gelten müssen, zum Beispiel mit `npm install -g`.
- Mikrofon: nur zum Diktieren auf Knopfdruck, die Aufnahme verlässt den Rechner nicht (ADR-0074).

### iOS-Begleiter (TestFlight, `.github/workflows/ios-release.yml`)

Nutzt dieselben `APPLE_API_KEY`, `APPLE_API_ISSUER` und `APPLE_API_PRIVATE_KEY` (der Schlüssel
braucht die Rolle „App Manager“) und zusätzlich:

| Secret | Inhalt |
| --- | --- |
| `APPLE_DEVELOPMENT_TEAM` | Team ID (developer.apple.com → Membership) |

Vorher in App Store Connect eine App mit der Bundle ID `dev.devwerft.begleiter` anlegen. Nach dem Hochladen fragt Apple nach
der Verschlüsselung. Die Antworten auf alle Fragen der Stores stehen in [begleiter/store.md](begleiter/store.md).

### Android-Begleiter (`.github/workflows/android-release.yml`)

Actions → Android-Release → „Run workflow“ baut und signiert. Am Lauf liegen danach `DEVwerft-Begleiter.apk` zum direkten
Installieren und `DEVwerft-Begleiter.aab` für Google Play. Veröffentlicht wird nichts von selbst.

| Art | Name | Inhalt |
| --- | --- | --- |
| Secret | `ANDROID_KEYSTORE` | Schlüsselspeicher, base64 (`base64 -w0 begleiter.p12`, unter macOS `base64 -i begleiter.p12`) |
| Secret | `ANDROID_KEYSTORE_PASSWORD` | Passwort des Schlüsselspeichers |
| Secret | `ANDROID_KEY_ALIAS` | `begleiter` |
| Variable | `ANDROID_KEY_SHA256` | Optional: Fingerabdruck. Mit einem anderen Schlüssel bricht der Lauf ab |

Erzeugen, einmalig und lokal (`keytool` gehört zu Java):

```bash
keytool -genkeypair -keystore begleiter.p12 -storetype PKCS12 -alias begleiter \
  -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=DEVwerft Begleiter"
```

Datei und Passwort sicher aufheben, am besten an zwei Orten. Gehen sie verloren, lässt sich eine direkt installierte App nie
wieder aktualisieren. In der Play Console bei „Play App Signing“ denselben Schlüssel hochladen, statt Google einen
erzeugen zu lassen. Sonst kann niemand zwischen Play und direktem Download wechseln, ohne die App zu löschen.

Das Symbol kommt aus `mobile/icon`. Nach einer Änderung dort `npx tauri icon icon/icon.json -o <ordner>` im Ordner `mobile`
ausführen, `android/*` nach `mobile/src-tauri/gen/android/app/src/main/res` kopieren und `ios/*` ohne Alphakanal nach `mobile/icon/ios`.

### Wohin die Releases gehen (optional)

| Art | Name | Inhalt |
| --- | --- | --- |
| Variable | `RELEASE_REPO` | z. B. `dalu951/devwerft-releases`. Nötig, solange das Quell-Repo privat ist, denn Updates brauchen öffentlich abrufbare Dateien. |
| Secret | `RELEASE_TOKEN` | Fine-grained Token mit „Contents: Read and write“ auf `RELEASE_REPO` |
| Variable | `UPDATER_ENDPOINT` | Eigene Adresse der `latest.json` statt GitHub (muss https sein) |

### Spiegel auf git.ludmann.eu (`.github/workflows/mirror.yml`)

Überträgt nach jedem Merge `main` und bei jedem Release den Tag auf den eigenen Server, ohne dort etwas zu
überschreiben. Gearbeitet wird nur auf GitHub. Auf dem eigenen Server läuft `.forgejo/workflows/ci.yml`;
solange dieser Ordner existiert, führt Forgejo die Workflows aus `.github` nicht aus.

| Secret | Inhalt |
| --- | --- |
| `FORGEJO_MIRROR_TOKEN` | Zugangstoken von git.ludmann.eu, nur für dieses Repo, Recht `write:repository` |

## Hinweise zu CI-Runnern & Mobile

- **Kein Mac frei:** Findet GitHub 15 Minuten lang keinen Rechner für `macos-latest`, bricht der
  Mac-Bau ab. Beim Tag „Re-run failed jobs“ wählen. Beim Start von Hand lässt sich unter
  `macos_runner` stattdessen `macos-15-intel` wählen. Das Paket ist auf beiden universell, der Bau
  dauert dort aber rund anderthalb Stunden.
- **GitHub-Actions-Kontingent (`runner_id: 0`):** Schlagen Jobs im privaten Repo nach wenigen
  Sekunden ohne gestartete Schritte (`steps: []`) fehl, ist das Actions-Minutenkontingent erschöpft
  oder gesperrt. Dann lokal gegen dieselben Befehle wie `.github/workflows/ci.yml` prüfen oder
  einen Self-Hosted-Runner anbinden. Alle Workflows nutzen `Swatinem/rust-cache`, `concurrency` und
  SHA-gepinnte Actions, um Verbrauch und Lieferkettenrisiko gering zu halten.
- **Versionen:** Desktop-Release-Tags prüfen gegen `src-tauri/tauri.conf.json`; weicht
  `mobile/src-tauri/tauri.conf.json` ab, gibt `scripts/release-config.mjs` einen Hinweis aus.
- **Android:** `mobile.yml` baut Testpakete, signierte Pakete kommen aus `android-release.yml`.
