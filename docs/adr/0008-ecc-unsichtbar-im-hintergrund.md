# ADR-0008: ECC unsichtbar im Hintergrund

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft soll ECC zu 100 % einhalten, ECC aber nicht in den Vordergrund stellen.
  Nutzer beschreiben Aufgaben, Devwerft sorgt dafür, dass der Agent nach ECC arbeitet.
- **Entscheidung:**
  - **Sitzungen** starten das Harness nicht-interaktiv (`claude -p` bzw. `qwen -p`) mit
    `--output-format stream-json` und hängen per `--append-system-prompt` eine kurze
    Arbeitsanweisung an: Plan → Search-First → TDD → Review → Verification-Loop → Zusammenfassung.
    Die Details liefern die installierten ECC-Skills und -Agenten.
  - **Einrichtung** läuft automatisch vor der ersten Sitzung: fehlt ECC, installiert Devwerft
    `ecc-universal` per `npm install -g` und richtet das Harness mit dem Profil `developer` ein;
    meldet `ecc doctor` Fehler, läuft `ecc repair`. ECC-Hooks werden nur mit ausdrücklicher
    Zustimmung aktiviert (Schalter „Automatische Prüfungen“).
  - **Freiheit:** „Vorsichtig“ erlaubt Dateiänderungen (Claude `acceptEdits`, Qwen `auto-edit`),
    „Selbstständig“ auch Befehle (Claude `auto` mit Prüfung, Qwen `yolo`). Bei Claude gilt immer
    `--permission-prompts none`, weil niemand Rückfragen beantworten kann.
  - **Oberfläche:** Keine ECC-Begriffe im Vordergrund. Der Bereich „ECC“ heißt „Einrichtung“,
    ECC-Details stehen nur unter „Technische Details“.
- **Folgen:** Ein Harness wird über seine CLI gesteuert; Abbrechen sendet SIGTERM an die
  Prozessgruppe (Windows: Prozess beenden). Unterstützt sind zunächst Claude Code und Qwen Code,
  weitere Harnesses (Codex, OpenCode) brauchen nur einen weiteren Befehlsaufbau und denselben
  Stream-Leser, sofern ihr Format passt.
