# Datenschutz

DEVwerft hat keinen eigenen Server, kein Konto und keine Telemetrie. Deine Projekte und Daten liegen auf deinem Rechner.

## Was wo liegt

- **Deine Projekte** liegen in den Ordnern, die du gewählt hast.
- **Zugangsdaten** wie Tokens und Schlüssel liegen nur im Schlüsselbund deines Betriebssystems.
- **Einstellungen, Verlauf und Verbrauch** liegen im App-Ordner `dev.devwerft.app`.
- **Sicherungen** deiner Projekte liegen dort ebenfalls, bis du unter **Sicherung** einen anderen Ordner wählst.

Den App-Ordner findest du hier:

- Windows: `%APPDATA%\dev.devwerft.app`, Arbeitskopien paralleler Agenten unter `%LOCALAPPDATA%\dev.devwerft.app`
- macOS: `~/Library/Application Support/dev.devwerft.app`
- Linux: `~/.config/dev.devwerft.app` und `~/.local/share/dev.devwerft.app`

## Wohin DEVwerft Verbindungen aufbaut

- **Dein Agent und sein Modell:** Der Agent schickt deine Aufträge und die Teile des Projekts, die er liest, an seinen Anbieter. Dafür gelten dessen Regeln. Mit einem eigenen Modell bleibt alles auf dem Server, den du einträgst.
- **Einrichtung und Bausteine:** Beim Einrichten der Agenten und beim Bauen werden Pakete aus öffentlichen Verzeichnissen geladen, zum Beispiel von npm.
- **Git-Dienste:** Nur die, die du verbindest. Spiegel übertragen deine Commits dorthin, sobald du sie einschaltest.
- **osv.dev:** Für die Suche nach Sicherheitslücken gehen Namen und Versionen der verwendeten Pakete dorthin, nie dein Code. „Mein Produkt“ macht das bei der Prüfung und danach täglich, sonst nur, wenn du die Prüfung startest oder einschaltest.
- **GitHub:** Die Suche nach DEVwerft-Updates. Du kannst sie unten links abschalten.
- **Vermittlungsserver für das Handy:** Nur, wenn du ein Handy koppelst, und nur verschlüsselt.
- **MCP-Server und Ludmanager:** Nur, wenn du sie einrichtest.

## Was DEVwerft mit den Agenten macht

Wo ein Agent es erlaubt, schaltet DEVwerft dessen Nutzungsstatistik ab: bei Kimi Code, Gemini CLI und Qwen Code immer, bei Claude Code dann, wenn du ein eigenes Modell nutzt.

## Alles entfernen

Deinstalliere DEVwerft wie jedes andere Programm und lösche den App-Ordner. Damit verschwinden auch Sicherungen, die noch darin liegen. Zugangsdaten entfernst du am besten vorher in DEVwerft unter **Dienste**, **Modelle** und **MCP-Server**. Deine Projekte bleiben erhalten.
