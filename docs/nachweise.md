# Ist mein Download echt?

*[English below](#english).*

Ab Version 0.1.3 liegen auf der [Release-Seite](https://github.com/dalu951/devwerft/releases) drei
Nachweise neben den Paketen:

| Datei | Sagt dir |
|---|---|
| `SHA256SUMS` | ob die Datei unbeschädigt ankam |
| `Devwerft_VERSION_provenance.sigstore.json` | ob sie wirklich aus dem Quellcode dieses Projekts gebaut wurde |
| `Devwerft_VERSION_sbom.cdx.json` | welche fremden Bausteine in welcher Version darin stecken |

Am meisten sagt der **Herkunftsnachweis**. Prüfsummen allein schützen nicht vor jemandem, der die
Release-Seite verändern kann: Er könnte sie mit austauschen.

## Herkunft prüfen

Du brauchst die [GitHub CLI](https://cli.github.com) in einer aktuellen Version. Lade das Paket und
den Nachweis in denselben Ordner und setze unten Version und Dateinamen ein:

```bash
gh attestation verify Devwerft_0.1.3_amd64.deb \
  --repo dalu951/DEVwerft \
  --bundle Devwerft_0.1.3_provenance.sigstore.json \
  --signer-workflow dalu951/DEVwerft/.github/workflows/release.yml \
  --source-ref refs/tags/v0.1.3
```

Unter Windows in PowerShell gehört der Befehl in eine einzige Zeile, ohne die `\`.

Endet der Befehl ohne Fehler, stammt die Datei aus dem Release-Ablauf dieses Projekts, gebaut aus dem
Tag `v0.1.3`. Lass `--source-ref` nicht weg: Auch Probeläufe bekommen einen Nachweis, aber nie einen
für einen Tag. Bei `DEVwerft` zählt die Groß- und Kleinschreibung.

Meldet der Befehl einen Fehler, öffne die Datei nicht. Lade sie noch einmal, und wenn es dabei bleibt,
[melde es vertraulich](../SECURITY.md).

## Prüfsumme prüfen

- **Linux:** `sha256sum --check --ignore-missing SHA256SUMS`
- **macOS:** `shasum -a 256 --check --ignore-missing SHA256SUMS`
- **Windows (PowerShell):** `Get-FileHash .\Devwerft_0.1.3_x64-setup.exe` und das Ergebnis mit der Zeile in
  `SHA256SUMS` vergleichen. Groß- und Kleinschreibung ist egal.

## Stückliste lesen

Die Datei hat das Format [CycloneDX](https://cyclonedx.org) 1.6, das viele Prüfwerkzeuge verstehen.
Mit dem [OSV-Scanner](https://google.github.io/osv-scanner/) suchst du darin nach bekannten Lücken:

```bash
osv-scanner scan source -L Devwerft_0.1.3_sbom.cdx.json
```

- **Mehr als im Paket steckt:** Die Liste stammt aus den Sperrdateien. Sie nennt auch Bausteine, die nur
  zum Bauen und Testen, für andere Betriebssysteme oder für die Handy-App gebraucht werden.
- **Nicht aufgeführt:** Systembibliotheken, C-Quellcode, den ein Baustein selbst mitbringt (zum Beispiel
  SQLite und libgit2), und was DEVwerft erst auf deinen Klick lädt, etwa Sprachmodelle.
- **Als nicht erfasst vermerkt:** die Android-Bibliotheken der Handy-App. Ihre Gradle-Dateien nennt die
  Liste unter `devwerft:not-covered`.

## Was die Nachweise nicht sagen

- Sie belegen, woher eine Datei kommt, nicht, dass sie fehlerfrei ist.
- `latest.json` ist die Liste, über die die App Updates findet. Jedes Paket darin prüft sie vor dem
  Installieren zusätzlich mit einer eigenen Signatur.
- Sie ersetzen kein Herstellerzertifikat. Windows und macOS warnen weiter, solange auf der Release-Seite
  steht, dass eine Version nicht signiert ist.
- Das Paket aus dem Microsoft Store signiert Microsoft. Es ist hier nicht dabei.
- Sie gelten nur für die Desktop-Pakete auf der Release-Seite, nicht für die Handy-App.

---

# English

From version 0.1.3 on, the [release page](https://github.com/dalu951/devwerft/releases) offers three
proofs next to the packages:

| File | Tells you |
|---|---|
| `SHA256SUMS` | whether the file arrived undamaged |
| `Devwerft_VERSION_provenance.sigstore.json` | whether it was really built from this project's source code |
| `Devwerft_VERSION_sbom.cdx.json` | which third-party components it contains, with versions |

The **provenance** tells you the most. Checksums alone don't protect against someone who can change the
release page, because they could replace those too.

## Check the provenance

You need a current version of the [GitHub CLI](https://cli.github.com). Download the package and the
provenance file into the same folder and fill in your version and file name:

```bash
gh attestation verify Devwerft_0.1.3_amd64.deb \
  --repo dalu951/DEVwerft \
  --bundle Devwerft_0.1.3_provenance.sigstore.json \
  --signer-workflow dalu951/DEVwerft/.github/workflows/release.yml \
  --source-ref refs/tags/v0.1.3
```

In PowerShell on Windows, put the command on a single line without the `\`.

If the command ends without an error, the file comes from this project's release workflow, built from the
tag `v0.1.3`. Don't leave out `--source-ref`: dry runs get a provenance too, but never one for a tag.
Upper and lower case matter in `DEVwerft`.

If the command reports an error, don't open the file. Download it again, and if the error stays, please
[report it privately](../SECURITY.md).

## Check the checksum

- **Linux:** `sha256sum --check --ignore-missing SHA256SUMS`
- **macOS:** `shasum -a 256 --check --ignore-missing SHA256SUMS`
- **Windows (PowerShell):** run `Get-FileHash .\Devwerft_0.1.3_x64-setup.exe` and compare the result with the
  line in `SHA256SUMS`. Upper and lower case don't matter.

## Read the bill of materials

The file uses the [CycloneDX](https://cyclonedx.org) 1.6 format, which many tools understand. The
[OSV-Scanner](https://google.github.io/osv-scanner/) searches it for known vulnerabilities:

```bash
osv-scanner scan source -L Devwerft_0.1.3_sbom.cdx.json
```

- **More than the package contains:** The list comes from the lockfiles. It also names components that are
  only needed for building and testing, for other operating systems or for the phone app.
- **Not listed:** system libraries, C source code that a component brings along (such as SQLite and
  libgit2), and what DEVwerft only downloads when you click, such as speech models.
- **Marked as not covered:** the phone app's Android libraries. The list names their Gradle files under
  `devwerft:not-covered`.

## What the proofs don't say

- They show where a file comes from, not that it is free of bugs.
- `latest.json` is the list the app uses to find updates. Before installing, the app also checks each
  package in it with a separate signature.
- They don't replace a publisher certificate. Windows and macOS keep warning you as long as the release page
  says that a version is not signed.
- The Microsoft Store package is signed by Microsoft and not covered here.
- They only cover the desktop packages on the release page, not the phone app.
