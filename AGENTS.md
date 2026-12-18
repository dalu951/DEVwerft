# AGENTS.md – Regeln für Coding-Agenten in diesem Repo

Dieses Projekt folgt der Arbeitsweise von Everything Claude Code (ECC).

1. **Plan vor Code:** Größere Änderungen erst als Plan (ECC `planner`), Architektur als ADR in `docs/adr/`.
2. **Search-First:** Vor neuem Code prüfen, ob es ECC, eine Crate oder ein Paket schon kann.
3. **TDD:** RED → GREEN → REFACTOR. Neuer Code ≥ 80 % Testabdeckung.
4. **Review:** CRITICAL/HIGH-Befunde vor dem Merge beheben.
5. **Verification-Loop vor jedem PR:** `cargo build`, `cargo clippy -- -D warnings`, `cargo test`,
   Frontend-Build, Typprüfung, Lint, Secret-Grep, Diff-Review.
6. **Sicherheit:** Keine Secrets im Code. Zugangsdaten nur im Schlüsselbund des Betriebssystems.
   Tauri-Capabilities so eng wie möglich.
7. **Datenschutz:** Keine Telemetrie, keine Daten an Server des Projekts.
8. **Commits:** Conventional Commits (`feat:`, `fix:`, `docs:` …), Feature-Branches, PR gegen `main`.
9. **ECC nie nachbauen:** ECC-Inhalte werden über `ecc-universal` installiert, nicht ins Repo kopiert.
