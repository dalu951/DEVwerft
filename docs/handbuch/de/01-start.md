# Installieren und loslegen

DEVwerft ist ein Programm für deinen Rechner. Es arbeitet mit KI-Helfern zusammen, die Software bauen, den sogenannten Agenten. Du sagst, was du haben möchtest. DEVwerft plant, lässt bauen, prüft das Ergebnis und kümmert sich danach darum.

## Was du brauchst

- Einen Rechner mit Windows 10 oder 11, macOS (Apple-Chip oder Intel) oder Linux. Unter Linux brauchst du Ubuntu 22.04, Debian 12, Fedora oder etwas Neueres.
- **Node.js** ab Version 18, kostenlos von `nodejs.org`. Damit richtet DEVwerft die Agenten ein.
- **Git**, kostenlos von `git-scm.com`. Damit wird jeder fertige Schritt gesichert.
- **Mindestens einen Agenten**, zum Beispiel Claude Code oder Codex. Dafür brauchst du meist ein Konto beim Anbieter, oft ein kostenpflichtiges.

## DEVwerft installieren

Lade die Datei für dein System von der Release-Seite: `github.com/dalu951/devwerft/releases`.

- **Windows:** Öffne die Datei, die auf `-setup.exe` endet, und folge den Schritten.
- **macOS:** Öffne die `.dmg` und ziehe DEVwerft in den Ordner „Programme“.
- **Ubuntu und Debian:** Öffne die `.deb` mit der Softwareverwaltung, oder tippe im Terminal `sudo apt install ./` und dahinter den Dateinamen.
- **Fedora und openSUSE:** Installiere die `.rpm`.
- **Andere Linux-Systeme:** Mach die `.AppImage` in den Dateieigenschaften ausführbar und öffne sie.

### Wenn dein Rechner warnt

Solange eine Version nicht mit einem Herstellerzertifikat signiert ist, warnen Windows und macOS beim ersten Start. Ob das so ist, steht bei jeder Version auf der Release-Seite. Lade DEVwerft nur von dort.

- **Windows:** Klicke auf „Weitere Informationen“ und dann auf „Trotzdem ausführen“.
- **macOS:** Versuche einmal, DEVwerft zu öffnen. Öffne dann „Systemeinstellungen“, „Datenschutz & Sicherheit“, scrolle nach unten und klicke auf „Dennoch öffnen“.

### Ist die Datei echt?

Ab Version 0.1.3 liegen auf der Release-Seite Nachweise neben den Paketen. Damit prüfst du, ob deine Datei unbeschädigt ist, ob sie wirklich aus dem Quellcode von DEVwerft gebaut wurde und welche fremden Bausteine darin stecken. Nötig ist das nicht. Wenn du es möchtest, führt dich der Link „Anleitung“ auf der Release-Seite durch die Schritte.

## Einen Agenten installieren

DEVwerft bringt keinen eigenen Agenten mit. Am einfachsten beginnst du mit Claude Code:

1. Öffne ein Terminal. Unter Windows heißt es „PowerShell“, auf dem Mac „Terminal“.
2. Füge den Befehl für dein System ein und drücke Enter.
3. Tippe danach `claude`, drücke Enter und melde dich im Browser an.

macOS und Linux:

```
curl -fsSL https://claude.ai/install.sh | bash
```

Windows (PowerShell):

```
irm https://claude.ai/install.ps1 | iex
```

Claude Code braucht ein bezahltes Claude-Konto oder ein Console-Konto. DEVwerft versteht außerdem Codex, Kimi Code, OpenCode, Gemini CLI, Antigravity CLI und Qwen Code. Wie du sie installierst, steht beim jeweiligen Anbieter. Mit einem privaten Google-Konto nimm [Antigravity CLI](04-agenten.md), Gemini CLI geht damit nicht mehr. Du kannst auch [ein Modell auf deinem Rechner oder einem eigenen Server](08-anpassen.md) nutzen, dann ohne Konto beim Anbieter.

## Der erste Start

Beim ersten Start führt dich DEVwerft durch vier kurze Schritte:

1. **Sprache:** Deutsch oder Englisch.
2. **Deine Agenten:** DEVwerft sucht, was installiert ist. Klicke auf „Alles einrichten“.
3. **Dein erstes Projekt:** Wähle „Ich habe eine Idee“, wenn du etwas Neues möchtest, oder füge einen vorhandenen Ordner hinzu.
4. **Alles bereit:** Hier kannst du noch einen Git-Dienst, eigene Modelle oder dein Handy verbinden. Das geht auch später.

Du kannst jeden Schritt überspringen. Die Ersteinrichtung startest du unter **Einrichtung** jederzeit neu.

## Einfache Ansicht oder alle Werkzeuge

Wer mit einer Idee beginnt, sieht nur die Bereiche, die man dafür braucht: **Wartet auf dich**, **Mein Produkt**, **Übersicht**, **Design**, **Sicherung**, **Einrichtung** und dieses Handbuch. Unten links schaltest du mit „Alle Werkzeuge zeigen“ um und mit „Einfache Ansicht“ wieder zurück.

Weiter geht es mit [Mein Produkt](02-mein-produkt.md).
