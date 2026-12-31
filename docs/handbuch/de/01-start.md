# Installieren und loslegen

DEVwerft ist ein Programm für deinen Rechner. Es arbeitet mit KI-Helfern zusammen, die Software bauen, den sogenannten Agenten. Du sagst, was du haben möchtest. DEVwerft plant, lässt bauen, prüft das Ergebnis und kümmert sich danach darum.

## Was du brauchst

- Einen Rechner mit Windows 10 oder 11, macOS (Apple-Chip oder Intel) oder Linux. Unter Linux brauchst du Ubuntu 22.04, Debian 12, Fedora oder etwas Neueres.
- Eine Internetverbindung und etwa 2 GB freien Platz.
- **Ein Konto bei einem KI-Anbieter**, zum Beispiel bei Claude oder ChatGPT, meist ein bezahltes. Mit einem starken Rechner geht es auch [ohne Konto mit einem eigenen Modell](08-anpassen.md).

Mehr musst du nicht vorbereiten. Git, Node.js und den Agenten installiert DEVwerft für dich.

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

## Was noch fehlt

DEVwerft sieht nach, was dein Rechner schon hat. Fehlt etwas, erscheint die Karte „Was noch fehlt“, in der Ersteinrichtung, in **Mein Produkt** und unter **Einrichtung**. Damit bist du in wenigen Minuten bereit:

1. Wähle, welche KI für dich arbeiten soll. Dabei steht, welches Konto du brauchst.
2. Klicke auf „Für mich installieren“. DEVwerft lädt das Fehlende direkt bei den Herstellern. Administratorrechte brauchst du nicht, und was schon da ist, bleibt unverändert.
3. Klicke auf den Knopf zum Anmelden und bestätige im Browser. Zeigt der Browser einen Code, füge ihn in der Karte ein.

Die drei Möglichkeiten:

- **Claude Code** braucht ein bezahltes Claude-Konto (ab Pro) oder ein Konto mit Abrechnung nach Verbrauch.
- **Codex** braucht ein bezahltes ChatGPT-Konto (ab Plus) oder ein Konto mit Abrechnung nach Verbrauch.
- **Eigenes Modell, ohne Konto** läuft auf deinem Rechner oder einem eigenen Server. Danach wählst du unter [Modelle](08-anpassen.md) das passende aus.

### Bleibt das aktuell?

Ja. Git, Node.js, Claude Code und Codex erneuert DEVwerft von selbst, wenn es sie installiert hat und eine neue Version der App neuere mitbringt. Das passiert im Hintergrund, sobald kein Agent, kein Terminal und kein Produkt läuft. Läuft eine neue Fassung auf deinem Rechner nicht, bleibt die alte. Unter **Einrichtung** siehst du bei „Von DEVwerft installiert“ den Stand. Was du selbst installiert hast, fasst DEVwerft nie an, das erneuerst du wie gewohnt.

### Lieber selbst installieren

Unter „Seite des Herstellers“ in der Karte findest du die Links. Klicke danach auf „Erneut prüfen“, ein Neustart ist nicht nötig. DEVwerft versteht außerdem Kimi Code, OpenCode, Gemini CLI, Antigravity CLI und Qwen Code. Wie du sie installierst, steht beim jeweiligen Anbieter. Mit einem privaten Google-Konto nimm [Antigravity CLI](04-agenten.md), Gemini CLI geht damit nicht mehr.

## Der erste Start

Beim ersten Start führt dich DEVwerft durch vier kurze Schritte:

1. **Sprache:** Deutsch oder Englisch.
2. **Deine Agenten:** DEVwerft sucht, was installiert ist, und holt auf Klick, was fehlt. Hast du schon Agenten, klicke auf „Alles einrichten“.
3. **Dein erstes Projekt:** Wähle „Ich habe eine Idee“, wenn du etwas Neues möchtest, oder füge einen vorhandenen Ordner hinzu.
4. **Alles bereit:** Hier kannst du noch einen Git-Dienst, eigene Modelle oder dein Handy verbinden. Das geht auch später.

Du kannst jeden Schritt überspringen. Die Ersteinrichtung startest du unter **Einrichtung** jederzeit neu.

## Einfache Ansicht oder alle Werkzeuge

Wer mit einer Idee beginnt, sieht nur die Bereiche, die man dafür braucht: **Wartet auf dich**, **Mein Produkt**, **Übersicht**, **Design**, **Sicherung**, **Einrichtung** und dieses Handbuch. Unten links schaltest du mit „Alle Werkzeuge zeigen“ um und mit „Einfache Ansicht“ wieder zurück.

Alle Werkzeuge stehen in höchstens 14 Einträgen. Diese enthalten mehrere Bereiche, zwischen denen du oben mit Reitern wechselst:

| Eintrag | Reiter |
|---|---|
| **Sitzungen** | **Sitzungen**, **Verlauf** |
| **Planen** | **Roadmap**, **Ideen** |
| **Code** | **Dateien**, **Prüfen**, **Git**, **Terminal** |
| **Pflege** | **Repo-Pflege**, **Automationen** |
| **Agenten** | **Modelle**, **Skills**, **MCP-Server**, **Gelernt** |
| **Verbindungen** | **Dienste**, **Handy** |

**Code → Git** heißt in diesem Handbuch: Eintrag „Code“, Reiter „Git“. Ein Eintrag öffnet den Reiter, den du dort zuletzt benutzt hast. Mit der Befehlspalette (Strg+K, am Mac ⌘K) kommst du in jeden Bereich direkt. **Neues Projekt** steht oben links in der Projektauswahl.

Weiter geht es mit [Mein Produkt](02-mein-produkt.md).
