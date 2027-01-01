//! Der Einrichtungsbefehl. Er führt Code aus dem Projekt aus (Installations-
//! skripte, eigene Skripte) und läuft deshalb erst nach der Freigabe und nur
//! abgeschottet.

use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::Serialize;

use super::{Copies, CopyError, carry, command};
use crate::care::{Ecosystem, Project, detect_projects};
use crate::ciwatch::log_excerpt;
use crate::git::Repo;
use crate::sandbox::{self, Finished, Job, Stopped};

const MAX_OUTPUT: usize = 8000;

/// Wie lange ein Befehl laufen darf und wie man ihn anhält.
pub struct SetupRun<'a> {
    pub limit: Duration,
    pub cancel: &'a AtomicBool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupReport {
    pub success: bool,
    /// Der Mensch hat angehalten.
    pub cancelled: bool,
    pub timed_out: bool,
    /// Der Befehl, der nicht geklappt hat.
    pub failed: Option<String>,
    /// Fehlerstellen und Ende seiner Ausgabe.
    pub output: String,
}

/// Was zu einem Projekt passen würde.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub setup: String,
    pub carry: Vec<String>,
}

impl Copies {
    /// Vorschlag aus Sperrdateien und nicht versionierten Einstellungen.
    pub fn suggest(&self, repo: &Repo) -> Result<Suggestion, CopyError> {
        let root = repo.main_root()?;
        let main = Repo::open(&root)?;
        let commands: Vec<String> = detect_projects(&root)
            .iter()
            .filter_map(|project| install_command(&root, project))
            .collect();
        Ok(Suggestion {
            setup: commands.join("\n"),
            carry: carry::suggest(&main, &root),
        })
    }

    /// Die Befehle, die eine Kopie des Projekts startklar machen: die
    /// eingestellten, sonst der Vorschlag.
    pub fn setup_commands(&self, repo: &Repo) -> Result<Vec<Vec<String>>, CopyError> {
        if let Some(settings) = self.settings(repo)? {
            return command::parse(&settings.setup);
        }
        let mut commands = command::parse(&self.suggest(repo)?.setup)?;
        let root = repo.main_root()?;
        for project in detect_projects(&root) {
            if install_command(&root, &project).is_none() {
                commands.extend(super::python_commands(&root, &project));
            }
        }
        Ok(commands)
    }

    /// Führt den Einrichtungsbefehl des Projekts in der Arbeitskopie aus.
    pub fn set_up(
        &self,
        repo: &Repo,
        name: &str,
        run: &SetupRun<'_>,
    ) -> Result<SetupReport, CopyError> {
        let copy = repo.worktree(name)?;
        let settings = self.settings(repo)?.unwrap_or_default();
        // Hooks & Co. und die Skripte, die der Befehl aufruft (ADR-0051).
        crate::trust::check(&copy.path)?;
        self.store.set_ready(&copy.path, false)?;
        let port = self.port(&copy.path);
        for words in command::parse(&settings.setup)? {
            let shown = words.join(" ");
            let failed = |output: String| SetupReport {
                success: false,
                cancelled: false,
                timed_out: false,
                failed: Some(shown.clone()),
                output,
            };
            let done = match launch(&copy.path, &words, port, run) {
                Ok(done) => done,
                Err(err) if err.kind() == ErrorKind::NotFound => {
                    return Ok(failed(format!(
                        "{} ist nicht installiert oder nicht im PATH.",
                        words[0]
                    )));
                }
                Err(err) => return Ok(failed(err.to_string())),
            };
            if !done.success {
                let output = format!("{}\n{}", done.stdout.trim(), done.stderr.trim());
                return Ok(SetupReport {
                    cancelled: done.stopped == Some(Stopped::Cancelled),
                    timed_out: done.stopped == Some(Stopped::TimedOut),
                    ..failed(log_excerpt(output.trim(), MAX_OUTPUT))
                });
            }
        }
        self.store.set_ready(&copy.path, true)?;
        Ok(SetupReport {
            success: true,
            cancelled: false,
            timed_out: false,
            failed: None,
            output: String::new(),
        })
    }
}

fn launch(
    dir: &Path,
    words: &[String],
    port: Option<u16>,
    run: &SetupRun<'_>,
) -> io::Result<Finished> {
    let (program, args) = words.split_first().ok_or(ErrorKind::InvalidInput)?;
    let found = crate::harness::resolve(&super::program_in(dir, program));
    let mut command = sandbox::command(&Job {
        program: &found.name,
        args: &found.args(args.iter().cloned()),
        workdir: dir,
        harness: None,
        read_only: false,
        fenced: false,
        reads: &[],
    })?;
    // Niemand kann hier Fragen beantworten.
    command.env("CI", "true");
    if let Some(port) = port {
        command.env("PORT", port.to_string());
    }
    sandbox::finish(command, None, run.limit, run.cancel)
}

/// Installiert genau, was in der Sperrdatei steht. Ohne Sperrdatei gibt es
/// keinen Vorschlag, der überall dasselbe ergibt.
pub(super) fn install_command(root: &Path, project: &Project) -> Option<String> {
    let dir = project.dir.as_str();
    let has = |file: &str| root.join(dir).join(file).is_file();
    // `flag` lenkt das Werkzeug in den Unterordner.
    let with = |program: &str, flag: &str, rest: &str| {
        if dir.is_empty() {
            format!("{program} {rest}")
        } else if dir.contains(' ') {
            format!("{program} {flag} \"{dir}\" {rest}")
        } else {
            format!("{program} {flag} {dir} {rest}")
        }
    };
    // Für ungeprüfte Läufe schaltet `supply::install` zusätzlich Installationsskripte,
    // Plugins und Quellpakete ab (bun `--ignore-scripts`, poetry `--no-plugins`,
    // `PIP_ONLY_BINARY=:all:`, `UV_NO_BUILD=1`, `POETRY_INSTALLER_ONLY_BINARY=:all:`).
    match project.ecosystem {
        Ecosystem::Npm if has("package-lock.json") || has("npm-shrinkwrap.json") => {
            Some(with("npm", "--prefix", "ci"))
        }
        Ecosystem::Npm if dir.is_empty() && (has("bun.lock") || has("bun.lockb")) => {
            Some("bun install --frozen-lockfile".into())
        }
        Ecosystem::Pnpm => Some(with("pnpm", "--dir", "install --frozen-lockfile")),
        Ecosystem::Yarn => Some(with("yarn", "--cwd", "install --frozen-lockfile")),
        Ecosystem::Python if has("uv.lock") => Some(with("uv", "--directory", "sync --frozen")),
        Ecosystem::Python if has("poetry.lock") => Some(with("poetry", "--directory", "install")),
        Ecosystem::Composer if has("composer.lock") => {
            Some(with("composer", "--working-dir", "install"))
        }
        // Cargo und Go laden selbst nach und teilen sich den Zwischenspeicher.
        _ => None,
    }
}
