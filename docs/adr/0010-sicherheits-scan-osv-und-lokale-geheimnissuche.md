# ADR-0010: Sicherheits-Scan mit OSV und lokaler Suche nach Zugangsdaten

- **Status:** angenommen (2026-12-18), Leser der Sperrdateien erweitert durch ADR-0045
- **Kontext:** Die Repo-Pflege soll bekannte Schwachstellen in Abhängigkeiten und versehentlich
  eingecheckte Zugangsdaten finden, ohne dass Nutzer zusätzliche Werkzeuge installieren müssen und
  ohne Code das Gerät verlassen zu lassen.
- **Optionen:** OSV-Scanner/gitleaks lokal voraussetzen · Werkzeuge der Ökosysteme (`npm audit`,
  `cargo audit`) · Sperrdateien selbst lesen und die offene OSV-API abfragen
- **Entscheidung:** Devwerft liest `Cargo.lock`, `package-lock.json`, `go.mod` und gepinnte
  `requirements.txt` selbst und fragt `api.osv.dev` (querybatch, dann Details je Schwachstelle).
  Es gehen nur Paketname, Ökosystem und Version hinaus. Zugangsdaten sucht Devwerft lokal mit
  festen Mustern in allen versionierten Dateien (≤ 1 MB); Treffer werden unkenntlich angezeigt,
  `devwerft:ignore` blendet eine Zeile aus. Für die CI erzeugt Devwerft einen Workflow mit
  OSV-Scanner und gitleaks (GitHub/Gitea/Forgejo Actions oder GitLab CI), der auch den
  gesamten Verlauf prüft.
- **Folgen:** Ein Scan funktioniert ohne Installation. Ohne Netz läuft nur die Suche nach
  Zugangsdaten, die Oberfläche sagt das. `pnpm-lock.yaml` und `yarn.lock` deckte
  anfangs nur der CI-Workflow ab, seit ADR-0045 liest DEVwerft sie selbst.
