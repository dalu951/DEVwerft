# ADR-0002: Bestehende Harnesses steuern statt eigenes Harness bauen

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft soll ECC zu 100 % einhalten und modellagnostisch sein. ECC unterstützt viele Harnesses (Claude Code als Referenz, Qwen, Codex, OpenCode, Kimi …).
- **Optionen:** Harness-CLIs als Prozesse steuern · eigenes Agenten-Harness in Rust
- **Entscheidung:** Harness-CLIs steuern. ECC-Updates kommen so automatisch an.
- **Folgen:** Abhängigkeit von den CLIs und Node.js ≥ 18. Wo ein Harness ECC-Hooks nicht unterstützt (z. B. Qwen), bildet Devwerft die Prüfungen als eigenen Schritt nach.
