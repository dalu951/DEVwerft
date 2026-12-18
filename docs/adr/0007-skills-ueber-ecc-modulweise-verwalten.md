# ADR-0007: Skills modulweise über ecc-universal verwalten

- **Status:** angenommen (2026-12-18)
- **Kontext:** Der Skill-Browser soll ECC-Skills installieren und entfernen. `ecc-universal` 2.2
  installiert Skills einzeln (`ecc install --skills <id>`), kennt aber kein Entfernen einzelner
  Skills: `ecc uninstall --target <harness>` entfernt alles, was ECC dort verwaltet. Manche Skills
  liegen gemeinsam in einem Modul (z. B. `tdd-workflow` und `verification-loop` in
  `workflow-quality`) und kommen nur zusammen.
- **Optionen:** Skill-Verzeichnisse selbst löschen · ECC deinstallieren und den Rest neu installieren ·
  Entfernen weglassen
- **Entscheidung:** Entfernen = Restinstallation mit `ecc install --modules … --dry-run` prüfen,
  dann `ecc uninstall --target`, dann `ecc install --modules <übrige Module>` mit
  `--enable-hooks`, falls `hooks-runtime` dabei ist, sonst `--no-hooks`. Installationsstand kommt
  aus `ecc list-installed --json` (Module aus den Operationen), Skills aus
  `ecc catalog components --family skill --json`, Beschreibung und Herkunft aus `SKILL.md` im
  installierten Paket.
- **Folgen:** Install-State und `ecc doctor` bleiben konsistent, Devwerft löscht keine Dateien
  selbst. Eigene Änderungen an ECC-verwalteten Dateien gehen beim Entfernen verloren; die
  Oberfläche sagt das vor der Bestätigung. Skills im selben Modul werden gemeinsam installiert und
  entfernt und als „im Paket mit“ angezeigt. Zunächst nur Harnesses mit Installation im
  Benutzerverzeichnis; projektbezogene Ziele folgen mit der Repo-Ansicht. Bietet ECC später ein
  Entfernen einzelner Skills, wird dieser Weg ersetzt.
