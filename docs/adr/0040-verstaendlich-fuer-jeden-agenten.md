# ADR-0040: Repositories, die jeder Agent versteht

- **Status:** angenommen (2026-12-22), ergänzt ADR-0011 und ADR-0037
- **Kontext:** Jeder Coding-Agent und jedes Modell soll dieses Repo und jedes mit DEVwerft
  angelegte Projekt ohne Vorwissen bearbeiten können. Bisher nannte die `AGENTS.md` nur
  Arbeitsregeln: keine Befehle, keinen Aufbau, keine Gewohnheiten. Gemini CLI liest von sich aus
  nur `GEMINI.md`, ältere Claude-Code-Versionen nur `CLAUDE.md`; beide sahen die Regeln nicht.
- **Optionen:** je Agent eine eigene vollständige Regeldatei (läuft auseinander) · Symlinks
  (unter Windows nur mit Sonderrechten) · Einstellungsdateien je Agent im Repo (vermischen sich
  mit denen des Nutzers) · eine Quelle und kurze Dateien, die sie einbinden
- **Entscheidung:**
  - **Eine Quelle:** `AGENTS.md` enthält Zweck, Aufbau, Befehle, Regeln und Gewohnheiten, und
    zwar vollständig ohne installiertes ECC. `CLAUDE.md` und `GEMINI.md` bestehen nur aus dem
    Import. Codex, OpenCode, Kimi Code und Qwen Code lesen `AGENTS.md` direkt.
  - **Kurz bleiben:** Einzelheiten stehen in `docs/architektur.md` und `docs/adr/README.md`, die
    ein Agent bei Bedarf öffnet. So passt der Einstieg auch in kleine Kontextfenster.
  - **Aktuell bleiben:** `scripts/agent-docs.test.mjs` vergleicht die Doku mit dem Quellcode
    (Module, Befehlsbereiche, ADR-Liste, npm-Skripte, Links) und läuft mit den Frontend-Tests.
  - **Neue Projekte** (`project/guide.rs`): DEVwerft schreibt dieselben drei Dateien. Die Befehle
    und der Aufbau stammen aus der gewählten Startvorlage. Beim leeren Projekt steht dort
    ausdrücklich, dass der erste Agent sie nach der Technikwahl einträgt. Spielprojekte behalten
    die `CLAUDE.md` des Studios und bekommen zusätzlich eine `GEMINI.md`.
  - **Startvorlagen laufen wie beschrieben:** Node & TypeScript nennt `typescript` als
    Entwicklungsabhängigkeit, sonst scheitert `npm run build`. Das Python-Paket trägt `src` für
    pytest ein, sonst scheitert die Prüfung im Feature-Ablauf. Das Anlegen bleibt offline.
- **Folgen:** Neue Module, Befehlsbereiche und ADRs brauchen eine Zeile Doku, sonst schlägt der
  Test fehl. Schon bestehende Projekte, die man in DEVwerft öffnet, werden nicht verändert.
