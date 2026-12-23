# ADR-0066: Verlauf durchsuchen, aufräumen und übernehmen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0018 und ADR-0024
- **Kontext:** Jede Liste las alle Verlaufsdateien vollständig. Mit jeder Sitzung dauert das
  länger. Eine Suche fehlte, alte Einträge blieben für immer oder waren mit „Entfernen“ sofort weg.
  Arbeit, die im Terminal begonnen hat, kannte die App nicht, und ein Wechsel des Agenten hieß, alles
  neu zu erklären.
- **Entscheidung:**
  - **Die Dateien bleiben die Quelle.** Daneben entsteht ein Verzeichnis in SQLite mit
    Volltextsuche (`rusqlite`, mitgebaut, FTS5 mit Trigrammen). Es liegt im Cache-Ordner, gehört nur
    dem Nutzer (0600) und lässt sich jederzeit neu aufbauen. Jeder Aufruf gleicht es über
    Änderungszeit und Größe mit den Ordnern ab. Trigramme finden auch Wortteile, etwa in
    zusammengesetzten Wörtern, ohne Rücksicht auf Akzente.
  - **Entfernen heißt Papierkorb.** Endgültig löscht nur der Mensch nach einer Rückfrage. Dann
    verschwindet der Text auch aus dem Verzeichnis, und die Anhänge (ADR-0065) gehen mit.
  - **Aufräumregel** (30, 90, 180 oder 365 Tage), ab Werk aus. Sie legt nur in den Papierkorb und
    zeigt vor dem Speichern, wie viel sie trifft. Laufendes und Zurückgeholtes fasst sie nicht an.
    Der Verbrauch steht in einer eigenen Datei und ändert sich nie.
  - **Übernahme aus dem Terminal** als Kopie, nur für das geöffnete Projekt und nur auf Klick.
    Gelesen wird die Ablage der Agenten, geschrieben wird dort nichts:

    | Agent | Ablage | Geprüft mit |
    |---|---|---|
    | Claude Code | `~/.claude/projects/<ordner>/*.jsonl` | 2.1.357 |
    | Codex | `~/.codex/sessions/<jahr>/<monat>/<tag>/*.jsonl` | 0.180.0 |
    | Gemini CLI | `~/.gemini/tmp/*/chats/session-*` | 0.74.1, dazu ältere JSON-Dateien |
    | Qwen Code | `~/.qwen/projects/<ordner>/chats/*.jsonl` | 0.31.0 |
    | Kimi Code | `~/.kimi-code/session_index.jsonl` und `wire.jsonl` | 2.9.1 |
    | OpenCode | `~/.local/share/opencode/opencode.db`, nur lesend | 1.19.6 und 2.6.7 |

  - **Übergabe an einen anderen Agenten** mit einer Kurzfassung aus drei belegbaren Teilen: die
    Aufträge im Wortlaut, die letzte Antwort als Zitat (über `foreign` bereinigt, ADR-0046) und der
    Stand laut Git. Kein Modell fasst zusammen, es entsteht also nichts Erfundenes und es kostet
    nichts. Der Text steht im Eingabefeld, und der Mensch startet selbst.
- **Verworfen:**
  - Den Verlauf ganz in SQLite ablegen: Die Dateien sind einzeln lesbar, sicherbar und überstehen
    ein beschädigtes Verzeichnis.
  - Eine eigene Suche ohne Datenbank: Bei 5.000 Sitzungen müsste sie jedes Mal 30 MB und mehr lesen.
  - Automatisch endgültig löschen, etwa nach Wochen im Papierkorb: Es ließe sich nicht zurücknehmen.
- **Nachweis:** 5.000 Sitzungen, Entwicklungsfassung in der echten App: Die Liste steht nach 0,2 s,
  Treffer nach 0,3 s. 3.978 Einträge wandern in 0,1 s in den Papierkorb, die 5.000 Verbrauchszeilen
  davor sind danach dieselben. Eine übernommene Sitzung lief mit echtem Claude Code weiter und ging danach an
  echtes Codex, beide gegen ein nachgestelltes Modell.
- **Folgen und Grenzen:**
  - Der erste Aufbau nach dem Update liest einmal alles. Er läuft kurz nach dem Start im Hintergrund.
    Wer sofort sucht, wartet einige Sekunden.
  - Ändert ein Agent seine Ablage, fehlen dessen Unterhaltungen in der Auswahl, bis der Leser
    angepasst ist.
  - Eigene Läufe der App sollen nicht als Terminal-Arbeit erscheinen. Claude Code, Codex und
    OpenCode 1 vermerken das selbst. Sonst zählen die Zeiten aus Verlauf und Verbrauch, dabei kann
    ein abgebrochener Lauf in der Auswahl auftauchen.
  - Wer eine übernommene Unterhaltung im Terminal weiterführt, sieht das Neue nicht in der App.
  - Einträge aus Projekten, die nicht in der Projektliste stehen, lassen sich nur lesen.
  - Die Sicherung der App-Daten enthält den Papierkorb nicht.
