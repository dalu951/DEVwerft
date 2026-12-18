# ADR-0004: Git mit gitoxide, Anbieter als Adapter

- **Status:** angenommen (2026-12-18)
- **Entscheidung:** Lokales Git über gitoxide, git2 als Rückfall für fehlende Funktionen. Jeder Dienst (GitHub, GitLab, Gitea/Forgejo, Bitbucket, Azure DevOps, selbstgehostet) ist ein Adapter hinter einem gemeinsamen Rust-Trait.
- **Folgen:** Neue Anbieter ohne Kernänderung. Zugangsdaten im Schlüsselbund des Betriebssystems.
