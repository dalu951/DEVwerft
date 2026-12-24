# ADR-0026: Rückfragen und Freigaben live beantworten

- **Status:** angenommen (2026-12-19), ergänzt ADR-0002, ADR-0012 und ADR-0015
- **Kontext:** Im Hintergrund lehnten Agenten bisher alles ab, was eine Freigabe gebraucht hätte,
  und Fragen an den Menschen liefen ins Leere. Nutzer sollen stattdessen live antworten, am
  Desktop oder unterwegs im Begleiter, und auf dem Handy sehen, wie weit ein Feature-Ablauf ist.
- **Entscheidung:**
  - **Claude Code** läuft dafür im Steuer-Modus: `-p --input-format stream-json
    --permission-prompt-tool stdio --permission-prompts host`. Die Aufgabe geht als erste
    Nachricht über stdin. Freigaben und Fragen (`AskUserQuestion`) kommen als
    `control_request` (`can_use_tool`) auf stdout, Devwerft antwortet mit `control_response`
    (`allow` mit `updatedInput`, bei Fragen ergänzt um `answers`, oder `deny` mit Hinweis).
    Nach dem `result` schließt Devwerft stdin, damit der Prozess endet. Mit Claude Code 2.1.353
    und einem lokalen Test-Modell geprüft.
  - Die Freiheitsstufe bleibt die Grenze: Rückfragen kommen nur für das, was sie nicht ohnehin
    erlaubt. Schalter „Rückfragen an mich“ in der freien Sitzung, standardmäßig an.
  - Andere Agenten (Codex, Kimi Code, OpenCode, Gemini CLI, Qwen Code) bieten im
    Nicht-interaktiv-Modus kein solches Protokoll; für sie bleibt es beim Ablehnen
    (`HarnessKind::live_questions`). Der geführte Ablauf (ADR-0012) fragt weiterhin nicht.
  - Ereignisse `approval`, `question`, `answered`. Die vollständige Werkzeug-Eingabe (z. B. ganze
    Dateien) bleibt auf dem Desktop; Oberfläche und Handy sehen nur Befehl, Pfad oder Plan.
  - Die erste Antwort gilt, egal von welchem Gerät; eine zweite bekommt „schon beantwortet“.
  - **Begleiter:** neue Nachricht `answer` (Handy → Desktop) und `error` (Desktop → Handy) im
    Protokoll `devwerft/begleiter/1` (rein additiv). Der Status nennt offene Anfragen, damit ein
    später verbundenes Handy sie beantworten kann, und kennzeichnet Feature-Abläufe. Deren
    Meldungen gehen als `{"kind":"flow","event":…}` mit. Sitzungen und Abläufe teilen sich eine
    Nummernfolge. Bei Rückfragen und am Ende eines Ablaufs zeigt die App eine Mitteilung
    (`tauri-plugin-notification`, nur iOS/Android, solange die Verbindung besteht).
- **Folgen:** Gekoppelte Geräte können jetzt Befehle freigeben. Das passt zum Vertrauensmodell
  aus ADR-0015 (nur eigene, gekoppelte Geräte); „Entfernen“ entzieht das sofort. Anfragen und
  Antworten stehen im Sitzungsverlauf (Eintrag `request`), daher sind sie nach einem
  Ansichtswechsel wieder da und beantwortbar. Push-Mitteilungen bei geschlossener App bräuchten
  einen Dienst und sind nicht geplant.
- **Nachtrag (2026-12-24):** Auch Kimi Code und OpenCode fragen in der freien Sitzung nach, über ACP (ADR-0082).
  Codex, Qwen Code und Gemini CLI ebenso, siehe ADR-0086.
