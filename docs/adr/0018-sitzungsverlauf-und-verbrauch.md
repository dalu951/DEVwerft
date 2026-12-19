# ADR-0018: Sitzungsverlauf und Verbrauch

- **Status:** angenommen (2026-12-19)
- **Kontext:** Freie Sitzungen lebten nur im Zustand der Ansicht. Wer zwischendurch die
  Roadmap öffnete, verlor den Verlauf, obwohl der Agent im Hintergrund weiterarbeitete. Außerdem
  war nicht zu sehen, welches Modell in welchem Projekt wie viel verbraucht.
- **Entscheidung:**
  - **Verlauf im Backend.** `session_start` bekommt eine Verlaufs-ID aus der Oberfläche. Das
    Backend schreibt jedes Ereignis in einen `SessionRecord` (Aufträge, Antworten,
    Arbeitsschritte, Ergebnisse, Agent, Modell, Kosten, Tokens) und speichert ihn beim Start und
    am Ende jedes Laufs als JSON-Datei unter `<App-Daten>/history/<id>.json`. Nachfragen in
    derselben Sitzung hängen sich an denselben Verlauf.
  - **Wieder anhängen.** Laufende Sitzungen merkt sich das Backend mit ihrem Ereigniskanal.
    `session_attach` tauscht den Kanal unter derselben Sperre, unter der Ereignisse verbucht
    werden, und liefert den bisherigen Stand. So geht beim Ansichtswechsel nichts verloren.
    Sitzungen, die beim Beenden der App noch liefen, erscheinen als „Unterbrochen“.
  - **Tokens aus allen Agenten.** `SessionEvent::Finished` trägt neben den Kosten die Tokens:
    Claude Code/Qwen Code (`usage`, inklusive Cache), Codex (`turn.completed.usage`), OpenCode
    (Summe der `step_finish`-Tokens), Gemini CLI (`stats`). Kimi Code meldet keine.
  - **Verbrauch als eigene Liste.** Jeder abgeschlossene Lauf (freie Sitzung, Roadmap-Planung,
    Feature-Ablauf als ein Eintrag) landet als Zeile in `<App-Daten>/usage.jsonl`: Zeit, Projekt,
    Agent, Modell, Kosten, Tokens. Ohne Inhalte. Das Modell kommt vom Agenten selbst, sonst aus
    dem eigenen Modell-Profil (ADR-0014), sonst „Standardmodell“.
  - **Oberfläche.** „Sitzungen“ zeigt unter dem Eingabefeld die letzten Sitzungen des Projekts
    und den Verbrauch des Monats; eine Sitzung lässt sich öffnen, fortsetzen oder entfernen.
    „Modelle“ zeigt den Verbrauch nach Modell und nach Projekt für 7 Tage, den Monat oder gesamt.
- **Folgen:** Verlauf und Verbrauch bleiben auf dem Rechner (keine Telemetrie). Die Dateien
  wachsen mit; je Sitzung werden höchstens 1500 Einträge aufgehoben, ältere Arbeitsschritte
  fallen zuerst weg. Der Feature-Ablauf hat noch keinen eigenen Verlauf, nur Verbrauch.
