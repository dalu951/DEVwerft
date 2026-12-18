# Devwerft

> Die Werft für deine Repos: ein natives Entwickler-Cockpit rund um
> [Everything Claude Code (ECC)](https://github.com/affaan-m/ECC).

**Status:** Planungsphase, noch kein lauffähiger Code.

## Was Devwerft werden soll

- **ECC-treu:** Installiert und pflegt ECC ausschließlich über das offizielle Paket
  `ecc-universal` und führt dessen Workflows (Plan → Branch → TDD → Review →
  Verification → PR) als geführte Abläufe.
- **Modellagnostisch:** Steuert vorhandene Harnesses (Claude Code, Qwen Code, Codex,
  OpenCode, Kimi Code …). Jedes Modell-Backend mit kompatiblem Endpunkt lässt sich
  anbinden, auch selbstgehostete.
- **Skills:** Skill-Browser mit Installation, Herkunft und Version.
- **Git:** Lokales Git eingebaut, dazu GitHub, GitLab, Gitea/Forgejo, Bitbucket,
  Azure DevOps und selbstgehostete Instanzen.
- **Sorglose Repo-Pflege:** Abhängigkeiten, Branches, Releases, Issues/PRs,
  Sicherheits-Scans automatisiert.
- **Desktop und Mobile:** Windows, macOS, Linux, dazu ein Mobile-Begleiter für iOS
  und Android, der sich direkt mit dem eigenen Desktop koppelt.
- **Deine Daten bleiben bei dir:** Kein zentraler Server, keine Telemetrie.

## Technik

Tauri 2 · Rust-Kern · Svelte 5 · gitoxide/git2 · iroh. Begründungen in
[`docs/adr/`](docs/adr/).

## Lizenz

[MIT](LICENSE)
