# ADR-0011: Spielprojekte mit Claude Code Game Studios auf ECC

- **Status:** angenommen (2026-12-18)
- **Kontext:** „Neues Projekt“ soll zwischen „App oder Website“ und „Spiel“ unterscheiden. Für
  Spiele gibt es mit [Claude Code Game Studios](https://github.com/donchitos/claude-code-game-studios)
  (MIT, im Folgenden „Game Studios“) eine fertige Projektvorlage mit eigener `CLAUDE.md`,
  Skills (`/prototype`, `/start`, …), Agenten, Hooks und `project.yaml`. ECC soll trotzdem immer
  laufen (ADR-0003, ADR-0008). Beide bringen Hooks, Regeln und Skills mit, also muss klar sein,
  wer wofür zuständig ist.
- **Beobachtung (ECC 2.2.3, Game Studios v1.3.0):**
  - ECC liegt auf Benutzerebene (`~/.claude`), Game Studios auf Projektebene (`<projekt>/.claude`).
    Claude Code lädt beides; Hooks beider Ebenen laufen nebeneinander.
  - Namensgleich sind die Skills `design-system` (ECC-Modul `framework-language`) und
    `code-review` (ECC-Befehl, Game-Studios-Skill). Bei gleichem Namen gewinnt in Claude Code die
    Benutzerebene, also ECC, unabhängig davon, wer fachlich zuständig ist.
  - Game Studios arbeitet im Dialog („Darf ich … schreiben?“). Devwerft-Sitzungen sind
    nicht-interaktiv, lassen sich aber fortsetzen (`--resume`).
- **Entscheidung:**
  - **Vorlage:** „Spiel“ lädt Game Studios in einer festen Version (`v1.3.0`, Konstante im Kern)
    per `git clone --depth 1`, verwirft deren Historie und legt ein frisches Repository mit
    einem ersten Commit an. Die MIT-Lizenzdatei der Vorlage bleibt im Projekt. Nichts von
    Game Studios wird ins Devwerft-Repo kopiert.
  - **ECC immer:** Beide Projektarten bekommen dieselbe ECC-Einrichtung wie jede Sitzung
    (ADR-0008). Am ECC-Setup ändert der Spielmodus nichts.
  - **Zuständigkeit**, festgehalten in der `AGENTS.md` des neuen Projekts und per `@AGENTS.md` in
    dessen `CLAUDE.md` eingebunden, damit sie auch außerhalb von Devwerft gilt:
    - *Game Studios* führt bei Spielidee, Spieldesign (GDDs, `design-system`), Engine-Wahl,
      Prototyp, Assets, Level, Balancing, Playtests, Build und Spiel-Release.
      Für `design-system` liest der Agent ausdrücklich `.claude/skills/design-system/SKILL.md`
      des Projekts, weil sonst der gleichnamige ECC-Skill gewinnen würde.
    - *ECC* führt bei Planung von Code-Änderungen, Search-First, TDD, Code-Review
      (`code-review` = ECC), Sicherheits-Check, Verification-Loop, Git-Ablauf und Repo-Pflege.
    - Bei Widerspruch gilt die strengere Regel. Hooks beider Seiten bleiben aktiv; keine Seite
      schaltet die andere ab.
    - Der Dialog von Game Studios bleibt: Fragen stellt der Agent am Ende seiner Antwort, die
      Antwort kommt als Fortsetzung der Sitzung.
  - **Voraussetzungen** prüft Devwerft vor dem Anlegen: Git, Python 3, Bash und
    Chrome/Edge/Chromium. Fehlendes installiert Devwerft auf Wunsch mit dem Paketmanager des
    Systems (Windows `winget`, macOS `brew`, Linux `apt-get`/`dnf`/`pacman`/`zypper` über
    `pkexec`). Ohne passenden Paketmanager zeigt Devwerft, was fehlt und woher es kommt.
  - **Harness:** Game Studios ist für Claude Code gebaut. Mit Qwen Code fehlen Skills, Agenten und
    Hooks der Vorlage; Devwerft legt das Projekt trotzdem an und weist darauf hin.
  - **Kennzeichnung:** Jedes neue Projekt bekommt `.devwerft/project.json` mit Art und Vorlage
    (Name, Version, Quelle), damit spätere Bereiche (Roadmap, Pflege) die Projektart kennen.
- **Folgen:** Updates der Vorlage laufen über deren eigenes Verfahren (`UPGRADING.md`); Devwerft
  hebt die feste Version bewusst und prüft dabei die Überschneidungen neu. Kommen weitere
  namensgleiche Skills hinzu, wird die Liste in der `AGENTS.md`-Vorlage ergänzt.
