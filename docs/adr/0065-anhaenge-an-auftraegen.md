# ADR-0065: Bilder und Dateien an Aufträge anhängen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0043 und ADR-0057
- **Kontext:** Ein Bildschirmfoto sagt oft mehr als eine Beschreibung. Bisher musste man Dateien ins
  Projekt legen und den Pfad nennen. Jeder Agent nimmt Bilder anders entgegen, und manche tun so, als
  hätten sie eines gesehen. Reine Textmodelle lehnen die ganze Anfrage ab oder raten.
- **Entscheidung:**
  - **Kopie außerhalb des Projekts:** `attachments` legt Dateien je Auftrag in einen eigenen Ordner
    unter `anhaenge` im App-Datenordner. Die Oberfläche nennt nur Ordner und Dateinamen, nie Pfade.
    Der Agent darf genau diesen Ordner lesen, auch in der Abschottung. Höchstens 10 Dateien mit je
    25 MB.
  - **Weitergabe je Agent**, mit den echten Programmen gegen ein nachgebautes Modell geprüft:

    | Agent | Bilder | Andere Dateien |
    |---|---|---|
    | Claude Code | als Bildblock über `stream-json` | Pfad, Ordner mit `--add-dir` |
    | Codex | `--image` | Pfad |
    | OpenCode 1 und 2 | `--file` | Text und PDF mit `--file`, sonst Pfad |
    | Qwen Code | `@Pfad` und `--add-dir` | PDF mit `@Pfad`, sonst Pfad |
    | Kimi Code | Pfad und `--add-dir`, der Agent öffnet das Bild selbst | Pfad |
    | Gemini CLI | Pfad und `--include-directories`, der Agent öffnet das Bild selbst | Pfad |

    Der Auftrag nennt immer alle Dateien und kennzeichnet ihren Inhalt als Daten, nicht als
    Anweisung (ADR-0046).
  - **Probe statt Liste:** Ob ein eigenes Modell Bilder versteht, zeigt ein Beispielbild mit einer
    Zahl, die das Modell nennen muss. Namenslisten veralten, und manche Server verwerfen Bilder still.
    Die Probe läuft bei „Modell prüfen“ mit, sonst beim ersten angehängten Bild. Das Ergebnis steht am
    Profil. OpenCode und Qwen Code erfahren es über ihre Einstellungen, sonst halten sie Bilder zurück.
  - **Hinweis vor dem Start:** Versteht das Modell keine Bilder, steht das unter dem Anhang. Der Start
    bleibt möglich, das Bild geht dann nicht mit, und der Agent weiß, dass er es nicht sehen kann.
  - **Aufräumen:** Der Ordner verschwindet, wenn der Mensch den Eintrag endgültig aus dem Papierkorb
    löscht (ADR-0066). Was nie zu einem Auftrag wurde, räumt die App nach zwei Tagen beim Start weg.
    „Mein Produkt“ behält einen Ordner je Projekt, weil spätere Schritte die Vorlage noch brauchen.
  - **Zwischenablage unter Linux:** WebKitGTK verrät der Seite beim Einfügen weder Bild noch Datei.
    Dann liest die App die Zwischenablage selbst über GTK, das Tauri ohnehin mitbringt. Das geschieht
    nur beim Einfügen durch den Nutzer.
- **Alternativen:**
  - *Dateien im Projekt ablegen:* einfach, aber sie landen im nächsten Commit, und Bildschirmfotos
    zeigen oft Privates.
  - *Bild nur als Pfad im Auftrag:* Codex, OpenCode und Qwen Code sehen es dann nicht verlässlich.
  - *Plugin für die Zwischenablage:* eine Abhängigkeit und ein Recht mehr für eine kurze Funktion.
- **Folgen und Grenzen:**
  - Bei Claude Code, Codex und Gemini CLI mit eigener Anmeldung gilt „versteht Bilder“ als bekannt. Bei
    OpenCode, Qwen Code und Kimi Code mit eigener Anmeldung weiß die App nicht, welches Modell
    eingestellt ist, und sagt das.
  - Der Anbieter des Agenten bekommt den Anhang wie jeden anderen Teil des Auftrags.
  - Nicht dabei: Anhänge vom Handy, bei parallelen Agenten und an Aufgaben der Roadmap.
  - Windows und macOS sind nicht mit der echten App geprüft. Unter Windows zählen die Pfade zu den
    32.767 Zeichen eines Aufrufs, und Qwen Code sieht dort Bilder in Ordnern mit Leerzeichen im Namen
    womöglich nicht.
