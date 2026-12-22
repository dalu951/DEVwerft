# ADR-0037: Offline-Projektvorlagen und Oberflächen-Einstellungen

- **Status:** angenommen (2026-12-22), ergänzt ADR-0011
- **Kontext:** Neue App-Projekte starteten bisher komplett leer. Außerdem fehlten eine
  explizite Wahl zwischen System-, hellem und dunklem Erscheinungsbild sowie Voreinstellungen
  für Standard-Agent, Autonomie-Stufe und Projektordner.
- **Entscheidung:**
  - **Offline-Startervorlagen (`project/templates.rs`):** `StarterTemplate` unterstützt
    `blank` (Standard), `rust-cli`, `node-ts`, `python-pkg`, `go-app` und `web-static`.
    Alle Vorlagen werden rein lokal im Rust-Kern ohne Netzwerkzugang und ohne zusätzliche
    Abhängigkeiten erzeugt, danach folgt wie bisher der erste Git-Commit auf `main`. Die
    gewählte Vorlage wird in `.devwerft/project.json` gespeichert (außer bei `blank`).
    Bei Spielprojekten bleibt der bisherige Vorlagen-Klon (ADR-0011) unverändert.
  - **Erscheinungsbild (`theme.svelte.ts`):** Modus `system | light | dark` in
    `localStorage` (`devwerft.theme`). Bei expliziter Wahl setzt DEVwerft `data-theme` sowie
    `color-scheme` am `<html>`-Element; bei `system` wird das Attribut entfernt. CodeMirror
    (`prefersDark()`) und die globalen Stile (`app.css`, `ui.css`) sowie `Setup`, `NewProject`
    und `CommandPalette` werten `data-theme` vorrangig aus.
  - **Voreinstellungen (`prefs.svelte.ts`):** Standard-Agent, Standard-Autonomie
    (`careful | autonomous`) und Standard-Projektordner (synchron mit `devwerft.projectParent`)
    liegen ausschließlich lokal im Browser-Speicher des Fensters — keine Telemetrie, kein
    Server.
- **Folgen:** Neue Projekte sind sofort test- und startbar. Nutzer können das Design
  unabhängig vom Betriebssystem festlegen und wiederkehrende Voreinstellungen einmal pflegen.
