# Datenschutz

DEVwerft hat keinen eigenen Server, kein Konto und keine Telemetrie. Deine Projekte und Daten liegen auf deinem Rechner.

## Was wo liegt

- **Deine Projekte** liegen in den Ordnern, die du gewählt hast.
- **Zugangsdaten** wie Tokens und Schlüssel liegen nur im Schlüsselbund deines Betriebssystems.
- **Einstellungen, Verlauf und Verbrauch** liegen im App-Ordner `dev.devwerft.app`.
- **Entferntes aus dem Verlauf** liegt dort im Papierkorb, bis du es unter **Sitzungen → Verlauf** endgültig löschst. Für die Suche führt DEVwerft ein Verzeichnis im Cache-Ordner, das nur dein Benutzerkonto lesen kann.
- **Anhänge** an Aufträgen liegen dort im Ordner `anhaenge`, bis du den Eintrag im Papierkorb endgültig löschst.
- **Das Fehlerprotokoll** liegt dort im Ordner `diagnose`, auf höchstens etwa 250 KB begrenzt. Darin stehen Zeitpunkt und Art von Fehlern, aber keine Schlüssel, Aufträge oder Ordner. DEVwerft verschickt es nie.
- **Kopien der Einträge** aus Produkten mit Datenbank liegen dort im Ordner `produktdaten`, unverschlüsselt und nur für deinen Benutzer lesbar. Es bleiben höchstens 30 je Produkt und dazu die Kopien gemerkter Stände, auch wenn du die Begleitung beendest. Daneben liegen kleine Bilder der Startseite deiner Stände. Kopien von deinem eigenen Server liegen im Unterordner `server`, darin stehen auch Einträge und E-Mail-Adressen anderer. Abschalten und löschen kannst du sie unter „Einträge auf dem Server“.
- **Dateien wie `.env`**, die du parallelen Agenten mitgibst, liegen als Kopie in deren Arbeitskopie, bis du sie übernimmst oder verwirfst.
- **Sicherungen** deiner Projekte liegen dort ebenfalls, bis du unter **Sicherung** einen anderen Ordner wählst. Verschlüsselt sind sie nur, wenn du sie dort mit einem Passwort schützt.

Den App-Ordner findest du hier:

- Windows: `%APPDATA%\dev.devwerft.app`, Arbeitskopien paralleler Agenten und Fehlerprotokoll unter `%LOCALAPPDATA%\dev.devwerft.app`
- macOS: `~/Library/Application Support/dev.devwerft.app`
- Linux: `~/.config/dev.devwerft.app` und `~/.local/share/dev.devwerft.app`

## Wohin DEVwerft Verbindungen aufbaut

- **Dein Agent und sein Modell:** Der Agent schickt deine Aufträge mit ihren Anhängen und die Teile des Projekts, die er liest, an seinen Anbieter. Dafür gelten dessen Regeln. Mit einem eigenen Modell bleibt alles auf dem Server, den du einträgst. „Modell prüfen“ schickt nur festen Beispieltext und ein Beispielbild dorthin.
- **Einrichtung und Bausteine:** Beim Einrichten der Agenten und beim Bauen werden Pakete aus öffentlichen Verzeichnissen geladen, zum Beispiel von npm. Git und Node.js, die DEVwerft selbst installiert hat, kommen auch beim Erneuern direkt von GitHub und nodejs.org.
- **Ollama und GitHub:** Nur, wenn du ein Modell auf deinem Rechner einrichtest. Das Modell kommt aus dem Verzeichnis von Ollama, das Programm dazu von GitHub. Was du dem Modell schreibst, bleibt auf deinem Rechner.
- **Hugging Face:** Nur, wenn du ein Sprachmodell zum Diktieren lädst. Deine Aufnahmen verlassen den Rechner nie und werden auch nicht gespeichert.
- **Git-Dienste:** Nur die, die du verbindest. Spiegel übertragen deine Commits dorthin, sobald du sie einschaltest.
- **Netlify oder dein Webspace:** Nur, wenn du dein Produkt veröffentlichst. Übertragen werden die fertigen Dateien der Seite, die danach jeder mit der Adresse sehen kann. Bei einem Entwurf ist das jeder mit dem Link, bis du ihn verwirfst oder übernimmst.
- **Dein eigener Server:** Nur, wenn du ein Produkt mit Anmeldung dorthin veröffentlichst. Übertragen werden dein Produkt und seine Zugangsschlüssel. Einträge von deinem Rechner gehen nur mit, wenn du das beim ersten Mal auswählst. Einmal am Tag holt DEVwerft von dort eine Kopie der Einträge auf deinen Rechner. Das Passwort des Servers liegt im Schlüsselbund. Der Server selbst lädt Docker, Node.js und Caddy und holt das Zertifikat bei Let's Encrypt oder ZeroSSL. Richtest du dort den Wächter ein, liegt auch die Adresse auf dem Server, an die er schreibt.
- **Dein Handy im Heimnetz:** Nur, wenn du in „Mein Produkt“ auf „Code fürs Handy zeigen“ klickst. Dann ist dein Produkt höchstens 30 Minuten in deinem Netz offen, für jeden mit dem Code, bei Produkten mit eigener Datenbank nur für das erste Gerät. Deine echten Einträge sind nie dabei, höchstens eine Kopie, wenn du sie auswählst. Ins Internet geht dabei nichts.
- **Deine Datenbank im Netz:** Nur, wenn du vor dem Veröffentlichen auf „Das ist meine, sieh nach“ klickst. DEVwerft fragt dann, was ein Fremder sehen könnte, und behält davon nur die Namen der Felder.
- **Dein veröffentlichtes Produkt:** DEVwerft ruft es regelmäßig auf, um Ausfälle zu bemerken. Von deinem eigenen Server holt es auch Fehler und das, was andere unter „Etwas stimmt nicht“ melden, ohne deren Konto. An den Agenten geht eine Meldung erst, wenn du sie als Wunsch übernimmst. In „Mein Produkt“ schaltest du das unter „Was ich beobachte“ ab.
- **Vergabestelle deiner Domain:** Nur, wenn du das Ablaufdatum beobachten lässt. Sie erfährt einmal am Tag den Namen der Domain. Welche Stelle zuständig ist, steht in einem Verzeichnis der IANA.
- **osv.dev:** Für die Suche nach Sicherheitslücken gehen Namen und Versionen der verwendeten Pakete dorthin, nie dein Code. „Mein Produkt“ macht das bei der Prüfung und danach täglich, sonst nur, wenn du die Prüfung startest oder einschaltest.
- **Google:** Nur, wenn du in „Mein Produkt“ einen Browser zum Ausprobieren laden lässt. Beim Ausprobieren selbst lädt der Browser, was dein Produkt aus dem Netz einbindet.
- **GitHub:** Die Suche nach DEVwerft-Updates. Du kannst sie unten links abschalten.
- **Vermittlungsserver für das Handy:** Nur, wenn du ein Handy koppelst, und nur verschlüsselt.
- **Google, am Handy:** Unter Android liest ein Baustein von Google den QR-Code zum Koppeln. Das Bild bleibt auf dem Handy, Google bekommt aber technische Angaben zu Gerät und Scanner. Mit dem Kopplungstext geht es ohne ihn.
- **ntfy:** Nur, wenn du Hinweise aufs Handy einschaltest. Dorthin geht immer nur derselbe Satz, kein Projekt und kein Auftrag. Der Dienst sieht aber, wann ein Hinweis kommt und von welcher Internetadresse.
- **MCP-Server und Ludmanager:** Nur, wenn du sie einrichtest.

## Was DEVwerft mit den Agenten macht

Wo ein Agent es erlaubt, schaltet DEVwerft dessen Nutzungsstatistik ab: bei Kimi Code, Gemini CLI und Qwen Code immer, bei Claude Code dann, wenn du ein eigenes Modell nutzt. Bei Antigravity CLI geht das nur mit „Rückfragen an mich“. Ganz stellst du sie dort selbst ab: Gib in Antigravity CLI `/config` ein und schalte `Enable Telemetry` aus.

## Was Agenten auf deinem Rechner sehen

Agenten arbeiten abgeschottet. Sie sehen dein Projekt, die Werkzeuge zum Bauen und ihre eigene Anmeldung. Passwörter, Schlüssel und andere Ordner bleiben für sie unsichtbar. Unter Linux und macOS musst du dafür nichts einrichten.

- Ob der Schutz läuft, steht unter **Einrichtung** bei „Schutz deines Rechners“. Dort erlaubst du auch weitere Ordner oder schaltest ihn für ein Projekt ab.
- **Windows:** Klicke dort einmal auf **Schutz einrichten** und bestätige die Frage von Windows. DEVwerft legt damit zwei Konten an, unter denen nur Agenten arbeiten. Bis dahin steht dort „Teilweise geschützt“: Agenten bekommen keine Zugangsdaten aus der Umgebung, könnten deine Ordner aber lesen. Lege Projekte in deinen Benutzerordner. Was direkt unter `C:\` oder auf einem anderen Laufwerk liegt, könnten Agenten anderer Projekte lesen, aber nicht ändern. Eine Grenze setzt Windows selbst: Im Schutz lassen sich Rust und .NET nicht übersetzen, und PowerShell und das `curl` von Windows laden nichts aus dem Internet. Schalte den Schutz für Projekte mit Rust oder .NET ab. Dort können Agenten dann alles lesen, was du lesen kannst.
- **Internet:** Von Haus aus erreichen Agenten jede Adresse. Was im Projekt liegt, könnte ein Agent also verschicken, auch eine Datei `.env` mit Passwörtern. Schalte im Projekt **Internet nur für erlaubte Ziele** ein, dann erreicht er nur noch sein Modell, die üblichen Paketverzeichnisse und was du erlaubst. Braucht er mehr, steht das Ziel unter „Zuletzt gesperrt“, und du erlaubst es mit einem Klick.
- Lässt sich das Internet auf deinem Rechner nicht einschränken, sagt DEVwerft das dort. Das betrifft einige Linux-Systeme und Windows ohne eingerichteten Schutz.
- Befehle, die du selbst im Terminal startest, laufen ohne diesen Schutz.

## Alles entfernen

Deinstalliere DEVwerft wie jedes andere Programm und lösche den App-Ordner. Damit verschwinden auch Sicherungen, die noch darin liegen. Hast du unter Windows den Schutz eingerichtet, klicke vorher unter **Einrichtung** auf **Einrichtung entfernen**. Zugangsdaten entfernst du am besten auch vorher in DEVwerft unter **Verbindungen → Dienste**, **Modelle** und **Agenten → MCP-Server**. Deine Projekte bleiben erhalten. Lokale Modelle und Sprachmodelle liegen unter Windows im zweiten der oben genannten Ordner. Am einfachsten löschst du sie vorher unter **Agenten → Modelle**.
