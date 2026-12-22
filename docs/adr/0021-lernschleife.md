# ADR-0021: Lernschleife: Erkenntnisse der Agenten als Projektregeln

- **Status:** angenommen (2026-12-19)
- **Kontext:** ECC lernt über continuous-learning-v2 aus den Sitzungen: Hooks beobachten die
  Arbeit, ein Beobachter leitet daraus kleine Erkenntnisse mit einer Sicherheit ab
  (projektbezogen oder für alle Projekte). Diese Erkenntnisse wirken bisher nur dort, wo ECC sie
  liest. Devwerft soll sie sichtbar machen und bestätigte Erkenntnisse für alle Agenten
  verbindlich machen, ohne ECC-Begriffe in der Oberfläche (ADR-0008).
- **Entscheidung:**
  - **Lesen** nur über das offizielle Werkzeug von ECC (`instinct-cli.py export --scope all`,
    ADR-0003), aus dem global installierten `ecc-universal` oder aus `~/.claude/skills`. Das
    Projekt wird wie in den Hooks über `CLAUDE_PROJECT_DIR` zugeordnet.
  - **Übernehmen** schreibt eine Regel in einen markierten Abschnitt „Gelernte Regeln“ der
    `AGENTS.md` des Projekts. Alles außerhalb der Marken bleibt unberührt. Gibt es eine
    `CLAUDE.md` ohne Verweis auf `AGENTS.md`, wird `@AGENTS.md` angehängt, weil Claude Code
    die `AGENTS.md` sonst nicht liest. Eigene Regeln lassen sich ebenso hinzufügen.
  - **Für alle Projekte** nutzt `instinct-cli.py promote <id> --force`.
  - **Verwerfen** merkt sich Devwerft je Projekt im App-Ordner (`learning.json`), nicht im Repo.
  - **Ein/Aus** schreibt die Benutzer-Einstellung von ECC im Datenordner
    (`ecc-homunculus/config.json`, `observer.enabled`, Pausieren über die Datei `disabled`).
    Installierte ECC-Dateien werden nicht verändert, damit `ecc doctor` keine Abweichung
    meldet. Beim Einschalten werden die automatischen Prüfungen (Hooks) für neue Einrichtungen
    mit eingeschaltet, denn über sie wird beobachtet.
- **Folgen:** Regeln stehen im Repo und gelten für jeden Agenten, der `AGENTS.md` liest
  (Codex, OpenCode, Gemini, Kimi, Claude Code). Beobachtet wird nur, wo ECC-Hooks laufen;
  ohne Python 3 zeigt die Ansicht einen klaren Hinweis statt Erkenntnissen.
