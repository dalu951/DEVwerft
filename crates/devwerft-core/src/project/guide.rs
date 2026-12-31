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

/// Tauscht in der Anleitung eines leeren Projekts aus, was die Vorlage betrifft.
/// Eigene Ergänzungen bleiben.
pub(super) fn refit_guide(starter: StarterTemplate, name: &str, root: &Path) -> io::Result<()> {
    let file = root.join("AGENTS.md");
    let Ok(text) = fs::read_to_string(&file) else {
        return write_guide(starter, name, root);
    };
    let blank = about(StarterTemplate::Blank, name);
    let fresh = about(starter, name);
    let text = if text.contains(&blank) {
        text.replace(&blank, &fresh)
    } else {
        format!("{}\n\n{fresh}\n", text.trim_end())
    };
    fs::write(file, text)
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
    format!(
        "# AGENTS.md\n\n\
         Instructions for every coding agent and model working on {name}. This file is the single\n\
         source: `CLAUDE.md` and `GEMINI.md` only import it.\n\n\
         {}\n\n{RULES}",
        about(starter, name)
    )
}

/// Der Teil, der von der Vorlage abhängt.
fn about(starter: StarterTemplate, name: &str) -> String {
    let facts = facts(starter, &package_slug(name));
    format!(
        "## Project\n\n{}\n\n## Commands\n\n{}\n\n## Layout\n\n{}",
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
        StarterTemplate::WebData => Facts {
            project: "Web app with its own server and a SQLite database, in plain JavaScript for Node.js 22.13 or\n\
                      newer. No packages, no build step, no cloud account. It has no login and therefore only\n\
                      answers this computer. Never loosen that in `server/config.js`; if other people shall use\n\
                      it, add accounts first.",
            commands: SERVER_COMMANDS,
            layout: format!("{SERVER_LAYOUT}{SERVER_RULES}"),
        },
        StarterTemplate::WebLogin => Facts {
            project: "Web app with accounts, its own server and a SQLite database, in plain JavaScript for Node.js\n\
                      22.13 or newer. No packages, no build step, no cloud account. Everyone sees only their own\n\
                      entries and those of groups they belong to. New accounts need an invitation link. `Dockerfile` and `compose.yaml` put it on a server of one's own.",
            commands: SERVER_COMMANDS,
            layout: format!(
                "{SERVER_LAYOUT}\
                 - `server/accounts.js`, `server/passwords.js`: accounts, sessions, throttling. Reuse, never rebuild.\n\
                 - `server/groups.js`: groups, members, roles, invitation links. Reuse for everything people share.\n\
                 {SERVER_RULES}\
                 - Every address needs a signed-in user. `{{ open: true }}` lifts that for one address; never use it\n  \
                   for addresses that return or change data of people.\n\
                 - Every table with data of people has `group_id TEXT NOT NULL REFERENCES groups (id) ON DELETE\n  \
                   CASCADE`, and every query on it checks the membership, as in `server/entries.js`. Private data\n  \
                   goes to the personal group of the account, shared data to a group. Answer 404 for data of\n  \
                   others. Test each new address with a stranger, a member and an account outside the group.\n\
                 - Roles in a group: `owner` manages members, roles, links and the group itself, `member` adds and\n  \
                   changes entries, `reader` only reads. Keep these names and add no others. Every INSERT, UPDATE\n  \
                   and DELETE checks `WRITABLE` or `WRITERS`, as in `server/entries.js`; answer 403 to a reader and\n  \
                   hide in the page what the role may not do. Test each new address with every role.\n\
                 - Tables people fill in have `created_by TEXT REFERENCES users (id) ON DELETE SET NULL`. Whoever\n  \
                   deletes their account can take these rows along. Blocked accounts have `users.blocked = 1`.\n\
                 - `OPEN_SIGN_UP=yes` must keep allowing accounts without an invitation: DEVwerft creates its test\n  \
                   accounts with it. Never make that the default. Links are passed on by hand.\n\
                 - `server/reminders.js`, `server/messages.js`, `server/mail.js`, `server/jobs.js`: reminders, messages to\n  \
                   accounts, e-mail, timed jobs. Reuse, never rebuild. To notify people, call `messages.tell` in the same\n  \
                   transaction as its cause; it mails only those who agreed. Timed work is a job in `startJobs` that takes\n  \
                   what is due from the database, so that a restart neither loses nor repeats it.\n\
                 - E-mail goes out only with `PUBLIC_URL`, never from a preview or test. The `SMTP_…` values belong only in\n  \
                   `.env` on the server, as `E-MAILS.md` tells the user, never in `.devwerft/keys.json`. Tests use\n  \
                   `test/mailbox.js`."
            ),
        },
    }
}

const SERVER_COMMANDS: &str = "```sh\n\
    npm start  # run, then open the printed address\n\
    npm test   # test, no setup needed\n\
    ```\n\n\
    The environment variables `PORT` (0 picks a free one), `HOST` and `DATA_DIR` must keep working:\n\
    DEVwerft starts the app with them to check that strangers get no data.";

const SERVER_LAYOUT: &str = "- `server/app.js`: all addresses, written as `app.get(\"/api/…\", …)`, `app.put(\"/api/…/:id\", …)`\n\
    - `server/entries.js`: example table; copy its pattern for new ones\n\
    - `server/http.js`, `server/db.js`, `server/check.js`: web server, database, input checks\n\
    - `public/table.js`, `public/transfer.js`: CSV import and export. Reuse, never rebuild. `public/columns.js`\n  \
      names the columns (text, number, date, yes/no); keep it and the import address in step with the table.\n\
    - `server/files.js`, `server/storage.js`, `server/photos.js`, `public/files.js`: photos and files on entries.\n  \
      Reuse, never rebuild. Files of another table get a reference column of their own, checked in\n  \
      `server/files.js`. They leave only through `storage.open`, which never serves an upload as a page. Never\n  \
      write uploads elsewhere: only `data/` is backed up and rolled back together with the database.\n\
    - `migrations/`: the database, one numbered SQL file per change. Never edit an existing file.\n\
    - `public/`: the page. `test/`: tests with `node:test`, `test/help.js` starts the app for them.\n\
    - `data/`: the user's real data, never in Git. Never open, change or delete it; to try the app out,\n  \
      point `DATA_DIR` to another folder. Migrations must keep every existing entry.\n";

const SERVER_RULES: &str = "\n\
    Rules for this layout:\n\n\
    - Values reach SQL only as `?` parameters and the page only through `textContent`.\n\
    - Check every input with `server/check.js`; report problems with `new Problem(status, text)`.\n\
    - Keep the page free of inline scripts and foreign addresses, the content security policy blocks them.\n\
    - Access keys for other services: name them in `.devwerft/keys.json`, never their value. DEVwerft asks\n  \
      the user and passes them as `process.env` to the running app. Read them only in `server/`; without\n  \
      them the app starts and says what is missing. The page never gets to see a key.\n";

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
belongs to DEVwerft: `project.json` marks the project type, `roadmap.json` (if present) is the plan,
`keys.json` (if present) names the access keys the app needs.
";

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [StarterTemplate; 8] = [
        StarterTemplate::Blank,
        StarterTemplate::RustCli,
        StarterTemplate::NodeTs,
        StarterTemplate::PythonPkg,
        StarterTemplate::GoApp,
        StarterTemplate::WebStatic,
        StarterTemplate::WebData,
        StarterTemplate::WebLogin,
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
