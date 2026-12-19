<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/devwerft-logo-dark.svg">
    <img src="docs/brand/devwerft-logo-light.svg" alt="DEVwerft" width="560">
  </picture>
</h1>

> Die Werft für deine Repos: ein natives Entwickler-Cockpit rund um
> [Everything Claude Code (ECC)](https://github.com/affaan-m/ECC).

**Status:** Frühe Entwicklung. Lauffähig ist bisher die ECC-Statusseite.

## Entwickeln

Voraussetzungen: Rust (stable), Node.js 18+, die [Tauri-Systemvoraussetzungen](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev      # App starten
cargo test --workspace # Rust-Tests
npm run check          # Typprüfung der Oberfläche
```

| Ordner | Inhalt |
|---|---|
| `crates/devwerft-core` | Rust-Kern (ECC-Manager, später Git und Harnesses) |
| `crates/devwerft-link` | Kopplung Desktop ↔ Handy per iroh |
| `src-tauri` | Tauri-App, verbindet Kern und Oberfläche |
| `mobile/src-tauri` | Mobile-Begleiter für iOS und Android (Oberfläche: `src/routes/begleiter`) |
| `src` | Oberfläche in Svelte 5 |
| `docs/adr` | Architekturentscheidungen |

### Mobile-Begleiter

```bash
cd mobile
npx tauri dev                      # Begleiter als Fenster auf dem Desktop
npx tauri android init && npx tauri android dev   # Android (SDK + NDK nötig)
npx tauri ios init && npx tauri ios dev           # iOS (macOS + Xcode nötig)
```

Die CI baut bei Änderungen eine Debug-APK (Workflow „Mobile“), iOS auf Anforderung.

## Was Devwerft werden soll

- **Projekt-Zentrale:** Alle Projekte in einer Liste, Wechsel in der Seitenleiste und je
  Projekt eine Startseite mit Roadmap-Fortschritt, laufenden Agenten, offenen PRs,
  CI-Status und Pflege-Hinweisen.
- **ECC-treu:** Installiert und pflegt ECC ausschließlich über das offizielle Paket
  `ecc-universal` und führt dessen Workflows (Plan → Branch → TDD → Review →
  Verification → PR) als geführte Abläufe.
- **Modellagnostisch:** Steuert vorhandene Harnesses (Claude Code, Codex, Kimi Code, OpenCode,
  Gemini CLI, Qwen Code). Jedes Modell-Backend mit kompatiblem Endpunkt lässt sich
  anbinden, auch selbstgehostete.
- **Skills:** Skill-Browser mit Installation, Herkunft und Version.
- **Git:** Lokales Git eingebaut, dazu GitHub, GitLab, Gitea/Forgejo, Bitbucket (Cloud und Data Center),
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

## Logo

Logo und App-Icon liegen als SVG in [`docs/brand/`](docs/brand/). Die App-Icons in
`src-tauri/icons/` entstehen daraus mit `npx tauri icon docs/brand/devwerft-icon.svg`.
