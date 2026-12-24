# ADR-0038: Lint-, Coverage- und E2E-Smoke-Strategie

## Status
Angenommen, die Stufe von Hand unter 3 ersetzt ADR-0085

## Kontext
DEVwerft wächst über Desktop (`src-tauri`), Kernbibliothek (`crates/devwerft-core`), Begleit-Protokoll (`crates/devwerft-link`), Mobile-Begleiter (`mobile/`) und Svelte-5-Oberfläche (`src/`). Rust hat mit `cargo fmt`, `cargo clippy -- -D warnings` und `cargo test` bereits strenge Qualitätsgates. Im Frontend fehlten bisher ein Linter, Formatierungsregeln, Coverage-Messung und ein Dokument zur E2E-Smoke-Strategie.

## Entscheidung
1. **ESLint + Prettier:** Flat Config (`eslint.config.js`) mit `@eslint/js`, `typescript-eslint` und `eslint-plugin-svelte` sowie `.prettierrc` mit `prettier-plugin-svelte`. `npm run lint` prüft Fehler hart; bestehende bewusste Patterns (`{@html}` für QR-/Markdown-Rendering) bleiben Warnungen, bis sie gezielt refaktoriert werden.
2. **Coverage (≥ 80 % für neuen Code):** `@vitest/coverage-v8` über `npm run coverage` (Text- und JSON-Summary-Report). Ziel ist ≥ 80 % Zeilenabdeckung für neu hinzugefügte Module (`AGENTS.md` Regel 3).
3. **E2E-Smoke-Basis:**
   - Schnelle CI-Basis (jeder PR): statischer Vite-Build (`npm run build`), `svelte-check`, Vitest-Komponenten-/Guard-Tests (`scripts/theme-guard.test.mjs`, `scripts/release-config.test.mjs`) sowie vollständige Rust-Integrationstests inklusive echter `iroh`-Endpunkte (`crates/devwerft-link/tests/pairing.rs`).
   - Browser-basierte Smoke-Tests (Playwright gegen `npm run preview` mit gemocktem Tauri-`invoke` oder `tauri-driver`) laufen als optionale manuelle/nächtliche Stufe, damit normale PR-Läufe keine hunderte MB großen Browser-Downloads erzwingen.

## Folgen
- `npm run lint` und `npm run coverage` sind Teil der CI (`ci.yml`) und des lokalen Verification-Loops.
- Neue Frontend-Hilfsmodule bringen eigene Vitest-Dateien mit.
