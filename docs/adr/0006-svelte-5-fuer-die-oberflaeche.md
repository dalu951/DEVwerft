# ADR-0006: Svelte 5 für die Oberfläche

- **Status:** angenommen (2026-12-18)
- **Optionen:** Svelte 5 · React
- **Entscheidung:** Svelte 5 (statisch gebaut, ohne Server-Rendering) mit bits-ui/shadcn-svelte als Komponentenbasis.
- **Gründe:** Kompiliert zu kleinem JavaScript ohne Laufzeit-Framework, was in Mobile-WebViews spürbar flüssiger ist. Deutlich weniger npm-Abhängigkeiten als ein typischer React-Stack, also kleinere Lieferketten-Angriffsfläche. Ausgaben werden wie bei React standardmäßig escaped.
- **Folgen:** Kleineres Ökosystem als React. Editor- und Terminal-Bausteine (CodeMirror, xterm.js) sind framework-unabhängig und daher kein Hindernis.
- **Sicherheit unabhängig vom Framework:** strikte CSP, `{@html}` nur mit Sanitizer, Tauri-Capabilities minimal, Abhängigkeiten per `npm audit` und `cargo deny` geprüft.
