# ADR-0036: Editor mit Suchen & Ersetzen, Vorschau und Einstellungen

- **Status:** angenommen
- **Datum:** 2026-12-22

## Kontext

Der Bereich „Dateien“ unterstützte bislang Dateibaum, CodeMirror-Editor und
reine Projektsuche. Im Alltag fehlten:

1. Projektweites Suchen & Ersetzen (mit Probelauf / Dry-Run),
2. Sichere Vorschau für Markdown-Dateien und Bilder direkt im Editor,
3. Persistierte Editor-Einstellungen (Schriftgröße, Zeilenumbruch, Tab-Breite)
   mit Live-Umschaltung ohne Cursor-Verlust.

## Entscheidung

- **Ersetzen im Kern (`files/replace.rs`):** Nutzt denselben `.gitignore`-
  respektierenden Dateilauf wie die Suche (`tree::walker`), prüft jede Datei
  über `resolve_writable` (blockiert `.git` und Pfad-Ausbrüche), überspringt
  Binärdateien sowie Dateien über `MAX_EDIT_BYTES` und schreibt atomar via
  `write_atomic`.
- **Bildvorschau (`ProjectFiles::read_image`):** Erlaubt nur die Allowlist
  `png`, `jpg`, `jpeg`, `gif`, `webp`, `ico`, `svg` bis maximal 5 MiB. Die
  Base64-Kodierung nutzt die bereits eingebundene Crate `base64`. Die Anzeige
  erfolgt über `<img>` (wodurch SVG im Browser ohne Skriptausführung gerendert
  wird).
- **Sichere Markdown-Vorschau (`src/lib/markdown.ts`, `MarkdownPreview.svelte`):**
  Ein kleiner Block-/Inline-AST-Parser erzeugt typisierte Knoten, die
  ausschließlich mit Svelte-Markup gerendert werden (**kein `{@html}`**).
  Link-Ziele sind strikt auf `http://` und `https://` begrenzt; `javascript:`,
  `data:` und `file:` bleiben Klartext.
- **Editor-Einstellungen:** Persistiert in `localStorage` (`devwerft.editor`)
  und per CodeMirror-`Compartment`s live auf bestehende Ansichten angewendet.

## Konsequenzen

- Keine neuen Abhängigkeiten; vollständiger XSS-Schutz in der Markdown-Vorschau.
- Unveränderte offene Tabs werden nach einem Ersetzen automatisch neu geladen.
