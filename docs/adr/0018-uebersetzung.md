# ADR-0018: Übersetzung der Oberfläche (Deutsch, Englisch)

- **Status:** angenommen (2026-12-19)
- **Kontext:** DEVwerft soll als Open-Source-Projekt auch für englischsprachige Nutzer
  taugen. Bisher stehen alle Texte fest auf Deutsch in den Komponenten. Mehrere Threads
  arbeiten parallel an der Oberfläche, die Umstellung darf sie nicht ständig blockieren.
- **Geprüfte Alternativen:** `svelte-i18n` (Stores aus Svelte 4, Schlüssel nicht typisiert),
  Paraglide JS (gut, aber eigener Codegen-Schritt und Projektdatei für wenig Nutzen bei zwei
  Sprachen). Eigene Lösung mit gut 100 Zeilen, ohne Abhängigkeit.
- **Entscheidung:**
  - `src/lib/i18n/index.svelte.ts` hält die Sprache als Svelte-Rune; `t(key, params)` ist in
    Vorlagen damit automatisch reaktiv. Pluralformen über `Intl.PluralRules`
    (`{ zero?, one, other }`, Zahl in `count`), Platzhalter als `{name}`.
  - Texte liegen **je Bereich** in `src/lib/i18n/messages/<bereich>.ts`, Deutsch und Englisch
    in derselben Datei (`defineMessages`). Fehlt ein englischer Schlüssel, meldet TypeScript
    einen Fehler; ein Test prüft Platzhalter und doppelte Schlüssel. Ein neuer Bereich ist eine
    neue Datei und eine Zeile in `modules`, so kollidieren parallele Änderungen kaum.
  - Sprache: gespeicherte Wahl (`devwerft.locale`), sonst Systemsprache, sonst Deutsch.
    Umschalten unter „Einrichtung“, ohne Neustart.
  - Umstellung schrittweise, ein Bereich je PR. Neue Texte in noch nicht umgestellten
    Bereichen dürfen bis dahin Deutsch bleiben.
  - Meldungen aus dem Rust-Kern (Hinweise, Fehler) bleiben vorerst Deutsch; sie werden
    später über stabile Codes im Frontend übersetzt.
- **Folgen:** Komponenten nutzen `t()` statt fester Texte. Zahlen und Daten über
  `formatNumber`/`formatDate`, nicht mehr fest `de-DE`.
- **Nachtrag (2026-12):**
  - `FilesError` liefert über `to_wire()` stabile Codes im Format `[code] nachricht`; die
    Oberfläche wertet sie über `parseFileError()` aus (kein Textvergleich mehr in `FilesView`
    und `SearchPanel`). Weitere Rust-Module können schrittweise dasselbe Muster übernehmen.
  - Import-Alias auf SvelteKit-3-Subpath-Imports `#lib/*` (`package.json`) umgestellt.
  - Künftige Aufteilung des ~173-kB-Sprach-Chunks: Sobald `messages/*.ts` in separate
    `de/`- und `en/`-Dateien getrennt werden, kann die jeweils inaktive Sprache per
    dynamischem `import()` nachgeladen werden.
