# AGENTS.md – Einstieg für Coding-Agenten

Diese Datei gilt für jeden Agenten und jedes Modell. Sie ist die einzige Quelle für Regeln;
`CLAUDE.md` und `GEMINI.md` binden sie nur ein. Regeln immer hier ändern.

## Was ist das?

DEVwerft ist eine Desktop-App, die vorhandene Coding-Agenten (Claude Code, Codex, Kimi Code,
OpenCode, Gemini CLI, Antigravity CLI, Qwen Code) steuert und Repositories pflegt. Die Arbeitsweise kommt von
Everything Claude Code (ECC) und läuft unsichtbar im Hintergrund. Technik: Tauri 2, Rust,
Svelte 5 (SvelteKit 3 als SPA), dazu ein Handy-Begleiter über iroh.

## Wo liegt was?

| Ordner | Inhalt |
|---|---|
| `crates/devwerft-core` | Fachlogik ohne Oberfläche und ohne Tauri, Tests in `tests/` |
| `crates/devwerft-link` | Protokoll Desktop ↔ Handy |
| `crates/devwerft-speech` | Diktieren: Mikrofon, Sprachmodelle, whisper.cpp (ADR-0074) |
| `src-tauri` | Desktop-App: dünne Befehle (`src/commands/*.rs`) über dem Kern |
| `mobile/src-tauri` | Handy-Begleiter, Oberfläche in `src/routes/begleiter` |
| `src/lib` | Oberfläche: Komponenten, typisierte Aufrufe (`*.ts`), Texte (`i18n/messages`, Meldungen des Kerns in `i18n/core`) |
| `docs/adr` | Entscheidungen, Übersicht in [docs/adr/README.md](docs/adr/README.md) |
| `docs/handbuch` | Nutzerhandbuch auf Deutsch und Englisch, steht auch in der App |

Welches Modul wofür zuständig ist, wie ein Aufruf durch die Schichten läuft und wo Daten
liegen, steht in [docs/architektur.md](docs/architektur.md). Vor Änderungen dort nachsehen.

## Befehle

Alle Befehle laufen im Wurzelordner. Voraussetzungen: Rust (stable), Node.js ab 22, die
[Tauri-Systempakete](https://tauri.app/start/prerequisites/), CMake, ein C++-Compiler und unter
Linux `libasound2-dev`.

```bash
npm ci                                   # einmalig, nach jedem Wechsel der Sperrdatei
npm run tauri dev                        # App starten
cargo test -p devwerft-core --test flow  # eine Rust-Testdatei
npx vitest run src/lib/flow.test.ts      # eine Frontend-Testdatei
npm run e2e                              # Kernwege in der gebauten App, Linux und Windows
```

Vor jedem Pull Request müssen alle diese Prüfungen grün sein (dieselben wie in der CI):

```bash
npm run check
npm run lint
npm run coverage
npm run build                            # vor Clippy: Tauri braucht den Ordner build/
npm audit --omit=dev
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Die CI prüft Clippy, Tests und den Start der App auch unter Windows und macOS (ADR-0056). Pfade,
Programme und Zeilenenden in Tests deshalb nicht auf Linux zuschneiden.

## Regeln

1. **Plan vor Code:** Größere Änderungen erst planen: Ziel, Schritte, Risiken, Abnahmekriterien.
   Architekturentscheidungen als ADR in `docs/adr/` festhalten.
2. **Search-First:** Vor neuem Code prüfen, ob es das im Repo, in ECC, als Crate oder Paket schon gibt.
3. **TDD:** Erst ein fehlschlagender Test, dann die kleinste Umsetzung, dann aufräumen.
   Neuer Code hat mindestens 80 % Testabdeckung.
4. **Review:** Den eigenen Diff prüfen. CRITICAL- und HIGH-Befunde vor dem Merge beheben.
5. **Verification-Loop vor jedem PR:** alle Prüfungen von oben, dazu Secret-Grep und Diff-Review.
   Tests nie abschwächen, überspringen oder löschen, um grün zu werden.
6. **Sicherheit:** Keine Secrets im Code. Zugangsdaten nur im Schlüsselbund des Betriebssystems.
   Tauri-Capabilities so eng wie möglich.
7. **Datenschutz:** Keine Telemetrie, keine Daten an Server des Projekts.
8. **Commits:** Conventional Commits (`feat:`, `fix:`, `docs:` …), Feature-Branches, PR gegen `main`.
9. **ECC nie nachbauen:** ECC-Inhalte werden über `ecc-universal` installiert, nicht ins Repo kopiert.

## Gewohnheiten in diesem Code

- **Sprache:** Kommentare, Doku, Commits und Fehlermeldungen auf Deutsch. Bezeichner im Code
  englisch. Aufträge an Agenten (Prompts) folgen der Sprache der jeweiligen Datei.
- **Schichten:** Fachlogik gehört in `devwerft-core`, nicht in `src-tauri` oder Svelte.
- **Oberflächentexte** nie fest eintragen, sondern über `t("…")` und ein Modul in
  `src/lib/i18n/messages` auf Deutsch und Englisch. ECC-Begriffe erscheinen dort nicht.
- **Meldungen aus Rust** sind deutsch und ganze Sätze mit Platzhaltern, nicht aus Wortteilen gebaut. Die
  englische Fassung steht in `src/lib/i18n/core/<bereich>.ts`, der deutsche Satz ist der Schlüssel. `invoke`
  kommt aus `#lib/tauri`, Meldungen aus Ereignissen und Daten zeigt `said(…)` an (ADR-0089).
- **Texte, die einen Bereich nennen** („Modelle“, „Git“, Terminal), und alle Fehlermeldungen zeigt
  `<Pointed text={…} />` an. Dort führt der Name zum Bereich, auch wenn ihn die einfache Ansicht ausblendet.
  Neue Bereiche kommen in `src/lib/sections.ts`, als Reiter in einen vorhandenen Eintrag der Seitenleiste.
  `sections.test.ts` wacht darüber (ADR-0039, ADR-0115).
- **Importe** in der Oberfläche über `#lib/…`, nicht `$lib/…`.
- **Farben** nur über die CSS-Variablen aus `src/app.css`. Hell und Dunkel müssen beide
  funktionieren, `scripts/theme-guard.test.mjs` prüft das.
- **Dateien schreiben** mit `storage::write_atomic`; Lesen-Ändern-Schreiben in
  `storage::with_path_lock`. Zustandsdateien der App lesen mit `damaged::read`, damit eine
  beschädigte beiseitekommt, statt den Bereich zu sperren (ADR-0105).
- **Adressen** aus Eingaben prüft `devwerft_core::url`. Programme starten ohne Shell, mit
  einzelnen Argumenten und über `process::command`, sonst öffnet Windows ein Fenster (ADR-0061). Darauf folgt
  `held_output()` statt `output()`, sonst tauscht DEVwerft das Programm womöglich gerade aus (ADR-0118).
- **Links und Dateien öffnen** nur über `devwerft_core::browse`, sonst startet aus dem AppImage kein Browser.
  In der Oberfläche genügt `<a href=… target="_blank">` (ADR-0105).
- **Agenten und ihren Code** (Tests, Builds) nie direkt mit `Command::new` starten, sondern über
  `sandbox::command`, sonst fehlt die Abschottung (ADR-0043).
- **Neue Startwege für Agenten,** die im Projektordner schreiben, melden sich mit `Agents::claim` an,
  bevor sie etwas ändern. `Agents::started` gilt nur für Lesen und eigene Arbeitskopien (ADR-0098).
- **Programme aus npm** (Agenten, `ecc`, `npm`) erst mit `harness::resolve` auflösen, nie `.cmd`
  anhängen: Über `cmd.exe` scheitern mehrzeilige Aufträge unter Windows (ADR-0061).
- **`npm install` und `npm update`** im Projekt nur über `care::npm`, sonst bricht npm 10 bei manchen Versionssprüngen
  mit „edgesOut“ ab (ADR-0114).
- **Fremde Texte** (Issues, Pull Requests, Kommentare, CI-Protokolle, Notizen) kommen nur über
  `devwerft_core::foreign` in Aufträge an Agenten, nie roh und nie als Ziel des Nutzers (ADR-0046).
- **Git, das etwas ändert,** nur über `git::Repo` oder `care::git_command`, nie mit
  `Command::new("git")`: Hooks sind Code aus dem Projekt und laufen nur abgeschottet (ADR-0045).
  Den Index schreibt nie libgit2, sonst übersieht `git` Änderungen beim Commit (ADR-0100).
- **Dateien im Projekt suchen:** `.gitignore` allein übersieht, was trotzdem in Git steht. Nach
  `ignore::WalkBuilder` deshalb `git::overlooked` oder `git::tracked_below` ergänzen (ADR-0096).
- **Agenten-Einstellungen im Projekt** (Hooks, MCP, Skills) schreibt die App nur in `trust::keep`,
  sonst wartet der nächste Agent auf eine Freigabe (ADR-0051).
- **Fehler im Hintergrund** mit `diagnostics::fault` festhalten, nicht mit `eprintln!`. Stehen darin
  Worte von Nutzer oder Agent, mit `private_fault` (ADR-0055).
- **Dialoge** mit `Dialog.svelte`, nicht mit `window.confirm`. Eigene Fenster brauchen `trapFocus`.
- **Alles geht ohne Maus:** Bedienelemente haben einen Namen und einen sichtbaren Fokus. `e2e/` spielt
  die Kernwege in der CI durch und misst Hürden. Ändert sich ein Weg oder ein Auftrag an Agenten,
  den Durchlauf oder die Attrappe in `e2e/attrappen` anpassen (ADR-0085).
- **Tests ohne Netz und ohne echte Agenten:** HTTP, Programme und Agenten sind austauschbar.
  Vorlagen dafür stehen in `crates/devwerft-core/tests`.

## Doku gehört zur Änderung

Neues Modul oder neuer Befehlsbereich: Zeile in `docs/architektur.md`. Neue ADR: nächste freie
Nummer und Zeile in `docs/adr/README.md`. Neue Funktion für Nutzer: `README.md`, das passende
Kapitel in `docs/handbuch/de` und `docs/handbuch/en` und eine Zeile in `CHANGELOG.md`.
`src/lib/handbook.test.ts` prüft, dass beide Sprachen dieselben Abschnitte haben, jeder Bereich
der Seitenleiste vorkommt und zitierte Schaltflächen stimmen.
`scripts/agent-docs.test.mjs` schlägt fehl, wenn Einstieg und Quellcode auseinanderlaufen.
