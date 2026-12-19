# ADR-0031: Ideen und nächste Schritte

- **Status:** angenommen (2026-12-19)
- **Kontext:** Die Roadmap plant, was ansteht, aber niemand schlägt von sich aus vor, was als
  Nächstes sinnvoll wäre oder wie sich die Software verbessern ließe. Solche Vorschläge sollen
  nach jedem Arbeitsschritt und regelmäßig kommen, ohne den autonomen Betrieb zu stören, und
  sich per Klick in die Roadmap übernehmen lassen. ECC bleibt unsichtbar (ADR-0008).
- **Entscheidung:**
  - Neues Kernmodul `devwerft_core::ideas`: Ideenliste je Projekt (`IdeaBook`), Auftrag
    (`brief`), Auswertung der Antwort (`parse_reply`), Abgleich gegen Doppelte (`IdeaBook::add`),
    Zeitpunkt-Regeln (`due`) und Übernahme in die Roadmap (`adopt`).
  - **Nur lesend:** Der Ideen-Agent läuft mit `Autonomy::ReadOnly` und antwortet mit einem
    JSON-Block in seiner Schlussantwort. Er schreibt keine Dateien; das Format wird tolerant
    gelesen (eingezäunter Block, rohes JSON, fehlende Felder).
  - **Ablage außerhalb des Repositorys:** `<app_data_dir>/ideas/<fnv-hash-des-pfads>.json`.
    Vorschläge sind Arbeitsstoff, keine Projektgeschichte. Erst eine übernommene Idee wird als
    Roadmap-Aufgabe Teil des Repositorys. Einstellungen für alle Projekte in
    `<app_config_dir>/ideen.json`.
  - **Auslöser:** Ein Wächter-Thread im Backend schaut alle 20 s nach:
    - *nach einem Arbeitsschritt*: ein Agent aus `Agents` (Sitzung, Feature-Ablauf, paralleler
      Agent) ist verschwunden. Eigene Läufe (`ideas`, `roadmap`) zählen nicht.
    - *nach einem Merge*: der Fingerabdruck des Hauptbranchs (lokale und `origin`-Spitze) hat
      sich geändert.
    - *regelmäßig*: Abstand einstellbar (Standard täglich), nur für Projekte, die in den letzten
      14 Tagen geöffnet wurden.
    - Automatisch nur mit Ruhezeit (Standard 30 min), unter einer Obergrenze offener Ideen
      (Standard 12), nicht während in dem Projekt ein Agent arbeitet und immer nur ein Projekt
      zur Zeit. „Jetzt Ideen suchen“ geht immer.
  - **Keine Wiederholungen:** Titel werden über Wortmengen verglichen; was es schon gibt, auch
    verworfen oder übernommen, kommt nicht wieder. Höchstens 6 neue Ideen je Lauf.
  - **Übernahme:** wird eine `AddTask`-Änderung des Nutzers (Phase: vom Agenten genannt, sonst
    die der nächsten Aufgabe), mit Sicherung für „Rückgängig“. Wie jede Nutzer-Änderung plant
    danach ein Agent die Nachbarn integrierend ein (`ripple_brief` + `apply_agent_changes`,
    ADR-0013); das läuft im Backend und übersteht einen Ansichtswechsel.
  - Verbrauch beider Läufe landet im Verbrauch (ADR-0018).
- **Folgen:** Vorschläge kosten Tokens; Ruhezeit, Obergrenze und der Schalter „Von selbst Ideen
  suchen“ halten das im Rahmen. Der Wächter ist zugleich die Stelle, an der weitere
  zeitgesteuerte Agenten-Läufe andocken können.
