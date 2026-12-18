# ADR-0003: ECC nur über ecc-universal installieren

- **Status:** angenommen (2026-12-18)
- **Kontext:** ECC warnt ausdrücklich vor gestapelten Installationen.
- **Entscheidung:** Installation, Update, `doctor`, `repair`, `uninstall` laufen nur über `ecc-universal`. Devwerft liest Manifeste und Install-State, kopiert aber keine ECC-Dateien.
- **Folgen:** Versionen und Doctor-Ergebnisse sind in der Oberfläche sichtbar. Keine eigene ECC-Kopie im Repo.
