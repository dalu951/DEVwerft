//! Einstieg für Coding-Agenten in neuen Projekten (ADR-0040): eine
//! vollständige `AGENTS.md` mit Befehlen und Aufbau der Startvorlage, dazu
//! `CLAUDE.md` und `GEMINI.md`, die sie nur einbinden.

use std::fs;
use std::io;
use std::path::Path;

use super::templates::{StarterTemplate, package_slug};

/// Schreibt `AGENTS.md`, `CLAUDE.md` und `GEMINI.md` in ein neues App-Projekt.
pub(super) fn write_guide(starter: StarterTemplate, name: &str, root: &Path) -> io::Result<()> {
    fs::write(root.join("AGENTS.md"), agents_md(starter, name))?;
    fs::write(root.join("CLAUDE.md"), "@AGENTS.md\n")?;
    write_gemini_import(root)
}

/// Gemini CLI liest von sich aus nur `GEMINI.md`. Eine vorhandene bleibt.
pub(super) fn write_gemini_import(root: &Path) -> io::Result<()> {
    let path = root.join("GEMINI.md");
    if path.exists() {
        return Ok(());
    }
    fs::write(path, "@./AGENTS.md\n")
}

fn agents_md(starter: StarterTemplate, name: &str) -> String {
    let facts = facts(starter, &package_slug(name));
    format!(
        "# AGENTS.md\n\n\
         Instructions for every coding agent and model working on {name}. This file is the single\n\
         source: `CLAUDE.md` and `GEMINI.md` only import it.\n\n\
         ## Project\n\n{}\n\n\
         ## Commands\n\n{}\n\n\
         ## Layout\n\n{}\n\n{RULES}",
        facts.project, facts.commands, facts.layout
    )
}

struct Facts {
    project: &'static str,
    commands: &'static str,
    layout: String,
}

fn facts(starter: StarterTemplate, slug: &str) -> Facts {
    match starter {
        StarterTemplate::Blank => Facts {
            project: "The technology is not chosen yet. Whoever chooses it replaces this section, the commands\n\
                      and the layout below in the same change.",
            commands: "None yet. List the exact commands for setup, run, test, lint and build here.",
            layout: "Only `README.md` and these instructions exist so far.".into(),
        },
        StarterTemplate::RustCli => Facts {
            project: "Command line program in Rust (edition 2024).",
            commands: "```sh\n\
                       cargo run                                  # run\n\
                       cargo test                                 # test\n\
                       cargo clippy --all-targets -- -D warnings  # lint\n\
                       cargo fmt                                  # format\n\
                       cargo build --release                      # build\n\
                       ```",
            layout: "- `src/main.rs`: entry point, unit tests at the end of the file".into(),
        },
        StarterTemplate::NodeTs => Facts {
            project: "TypeScript package for Node.js 22.18 or newer (ES modules).",
            commands: "```sh\n\
                       npm install    # setup, once\n\
                       npm test       # test, runs the TypeScript files directly\n\
                       npm run build  # type check and compile to dist/\n\
                       ```",
            layout: "- `src/index.ts`: public functions\n\
                     - `test/`: tests with `node:test`, named `*.test.ts`\n\
                     - Import local files with their `.ts` extension in tests."
                .into(),
        },
        StarterTemplate::PythonPkg => Facts {
            project: "Python package for Python 3.11 or newer.",
            commands: "```sh\n\
                       PYTHONPATH=src python3 -m unittest discover -s tests  # test, no setup needed\n\
                       python3 -m pytest -q                                  # test, if pytest is installed\n\
                       python3 -m pip install -e .                           # install for local use\n\
                       ```",
            layout: format!(
                "- `src/{}/`: the package\n- `tests/`: tests, named `test_*.py`",
                slug.replace('-', "_")
            ),
        },
        StarterTemplate::GoApp => Facts {
            project: "Go program.",
            commands: "```sh\n\
                       go run .        # run\n\
                       go test ./...   # test\n\
                       go vet ./...    # lint\n\
                       gofmt -w .      # format\n\
                       go build ./...  # build\n\
                       ```",
            layout: "- `main.go`: entry point\n- `*_test.go`: tests next to the code".into(),
        },
        StarterTemplate::WebStatic => Facts {
            project: "Static website in HTML, CSS and JavaScript. No framework and no build step.",
            commands: "```sh\n\
                       python3 -m http.server 8000  # run, then open http://localhost:8000\n\
                       ```\n\n\
                       There are no automated tests yet. Whoever adds the first one lists its command here.",
            layout: "- `index.html`: page structure\n\
                     - `styles.css`: all styles\n\
                     - `app.js`: behaviour"
                .into(),
        },
    }
}

/// Arbeitsweise nach ECC, vollständig auch ohne installiertes ECC.
const RULES: &str = "\
## Rules

This project follows the Everything Claude Code (ECC) way of working. Use its skills if they are
installed. Without them these rules are complete.

1. Plan first: goal, phases, risks and acceptance criteria before editing code.
2. Search first: check the codebase and existing packages before writing new code.
3. Test-driven: write a failing test, make it pass with the smallest change, then refactor.
   New code has at least 80 % test coverage. Never weaken, skip or delete a test to get green.
4. Review your own diff and fix every CRITICAL or HIGH finding before finishing.
5. Before every hand-off run all commands above that check the code, and look for secrets in the
   diff. Report failures as they are.
6. Never commit secrets. Read them from the environment; `.env` files stay out of Git.
7. Conventional commits, feature branches, pull requests against `main`.

## Keep this file true

When commands, layout or conventions change, update this file in the same change. Keep it short and
move details to `docs/`. Record decisions that are hard to reverse in `docs/adr/`. `.devwerft/`
belongs to DEVwerft: `project.json` marks the project type, `roadmap.json` (if present) is the plan.
";

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [StarterTemplate; 6] = [
        StarterTemplate::Blank,
        StarterTemplate::RustCli,
        StarterTemplate::NodeTs,
        StarterTemplate::PythonPkg,
        StarterTemplate::GoApp,
        StarterTemplate::WebStatic,
    ];

    #[test]
    fn jede_vorlage_nennt_projekt_befehle_aufbau_und_regeln() {
        for starter in ALL {
            let text = agents_md(starter, "Mein Shop");
            for part in [
                "Mein Shop",
                "## Project",
                "## Commands",
                "## Layout",
                "## Rules",
            ] {
                assert!(text.contains(part), "{starter:?}: {part} fehlt");
            }
            assert!(text.lines().count() < 100, "{starter:?} ist zu lang");
        }
    }

    #[test]
    fn python_nennt_den_echten_paketordner() {
        let text = agents_md(StarterTemplate::PythonPkg, "Mein Shop");
        assert!(text.contains("`src/mein_shop/`"));
    }

    #[test]
    fn vorhandene_gemini_md_bleibt() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("GEMINI.md");
        fs::write(&file, "# Eigene\n").unwrap();
        write_gemini_import(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "# Eigene\n");
    }
}
