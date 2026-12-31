//! Git-Hooks des Projekts. Ein Hook ist Code aus dem Projekt: `.husky/pre-commit`
//! oder die Einstellungen von `pre-commit` kann ein Agent ändern. Deshalb laufen
//! Hooks nur abgeschottet (ADR-0043, ADR-0045), während Git selbst sie nie startet.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::error::GitError;
use super::native::config_hooks;
use super::repo::Repo;
use crate::process::HeldOutput;
use crate::sandbox::{self, Job, Stopped};

/// Länger darf kein Hook brauchen. Manche lassen alle Tests laufen.
const LIMIT: Duration = Duration::from_secs(15 * 60);
const MAX_REASON: usize = 2_000;

/// Hooks, die einen Commit prüfen oder verändern.
pub(super) const COMMIT_HOOKS: [&str; 4] = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
];

enum Found {
    File(PathBuf),
    /// Befehl aus den Git-Einstellungen, für die Shell.
    Line(String),
}

#[derive(Default)]
pub(super) struct HookCall<'a> {
    pub args: &'a [&'a str],
    pub input: Option<String>,
    pub index: Option<&'a Path>,
}

impl Repo {
    /// Ob es für dieses Ereignis einen aktiven Hook gibt.
    pub(super) fn has_hook(&self, event: &str) -> Result<bool, GitError> {
        Ok(!self.find_hooks(event)?.is_empty())
    }

    /// Lässt den Hook laufen, falls es ihn gibt. Lehnt er ab, ist das ein Fehler.
    pub(super) fn run_hook(&self, event: &str, call: &HookCall<'_>) -> Result<(), GitError> {
        let hooks = self.find_hooks(event)?;
        if hooks.is_empty() {
            return Ok(());
        }
        let root = real(self.workdir()?);
        for hook in hooks {
            let (program, args) = launch(&hook, call.args);
            let command = sandbox::command(&Job {
                program: &program,
                args: &args,
                workdir: &root,
                harness: None,
                read_only: false,
                fenced: false,
                reads: &outside(&hook, &root),
            });
            let failed = |reason: String| GitError::Hook {
                hook: event.to_string(),
                reason,
            };
            let mut command = command.map_err(|e| failed(e.to_string()))?;
            command
                .env("GIT_EDITOR", ":")
                .env("GIT_TERMINAL_PROMPT", "0")
                // LFS-Dateien überträgt die App selbst, mit Anmeldung.
                .env("GIT_LFS_SKIP_PUSH", "1");
            if let Some(index) = call.index {
                command.env("GIT_INDEX_FILE", index);
            }
            let input = call.input.clone().map(String::into_bytes);
            let done = sandbox::finish(command, input, LIMIT, &self.cancel)
                .map_err(|e| failed(e.to_string()))?;
            // Hooks wie lint-staged stellen selbst Dateien bereit.
            if let Ok(mut index) = self.inner.index() {
                let _ = index.read(false);
            }
            match done.stopped {
                Some(Stopped::TimedOut) => {
                    let minutes = LIMIT.as_secs() / 60;
                    return Err(failed(format!("nach {minutes} Minuten nicht fertig")));
                }
                Some(Stopped::Cancelled) => return Err(failed("angehalten".into())),
                None => {}
            }
            if !done.success {
                return Err(failed(reason(&done.stdout, &done.stderr)));
            }
        }
        Ok(())
    }

    fn find_hooks(&self, event: &str) -> Result<Vec<Found>, GitError> {
        let root = self.workdir()?;
        let mut found: Vec<Found> = config_hooks(root)
            .into_iter()
            .filter(|h| !h.disabled && !h.command.is_empty())
            .filter(|h| h.events.iter().any(|e| e == event))
            .map(|h| Found::Line(h.command))
            .collect();
        let file = self.hooks_dir(root).join(event);
        if is_executable(&file) {
            found.push(Found::File(file));
        }
        Ok(found)
    }

    /// Ordner der Hooks, auch mit `core.hooksPath` (z. B. Husky).
    fn hooks_dir(&self, root: &Path) -> PathBuf {
        let asked = self.has_git().then(|| {
            // Ohne die eigene Abschaltung fragen, sonst käme immer der leere Ordner.
            let out = crate::process::command("git")
                .current_dir(root)
                .args(["rev-parse", "--git-path", "hooks"])
                .held_output()
                .ok()?;
            let text = String::from_utf8(out.stdout).ok()?;
            let text = text.trim_end_matches(['\r', '\n']);
            (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text))
        });
        let dir = asked
            .flatten()
            .or_else(|| self.inner.config().ok()?.get_path("core.hooksPath").ok())
            .unwrap_or_else(|| self.inner.commondir().join("hooks"));
        real(&root.join(dir))
    }
}

/// Ohne `\\?\`: Der Pfad geht an eine Shell.
fn real(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_executable(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

/// Ordner eigener Hooks des Nutzers außerhalb des Projekts (`~/.githooks`).
fn outside(hook: &Found, root: &Path) -> Vec<PathBuf> {
    let Found::File(file) = hook else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for file in [file.clone(), real(file)] {
        if let Some(dir) = file.parent()
            && !dir.starts_with(root)
        {
            dirs.push(dir.to_path_buf());
        }
    }
    dirs
}

/// Wie Git: über die Shell, damit auch Skripte ohne `#!` laufen.
#[cfg(unix)]
fn launch(hook: &Found, args: &[&str]) -> (String, Vec<String>) {
    let mut line = match hook {
        Found::File(file) => vec![r#""$0" "$@""#.to_string(), file.display().to_string()],
        Found::Line(command) => vec![format!(r#"{command} "$@""#), "hook".to_string()],
    };
    line.insert(0, "-c".into());
    line.extend(args.iter().map(ToString::to_string));
    ("sh".into(), line)
}

/// Unter Windows bringt Git seine eigene Shell mit, erreichbar über einen Alias.
#[cfg(not(unix))]
fn launch(hook: &Found, args: &[&str]) -> (String, Vec<String>) {
    let (alias, file) = match hook {
        Found::File(file) => (
            r#"!f() { "$@"; }; f"#.to_string(),
            Some(file.display().to_string().replace('\\', "/")),
        ),
        Found::Line(command) => (format!("!{command}"), None),
    };
    let mut line = vec![
        "-c".into(),
        format!("alias.devwerft-hook={alias}"),
        "devwerft-hook".into(),
    ];
    line.extend(file);
    line.extend(args.iter().map(ToString::to_string));
    ("git".into(), line)
}

/// Das Ende der Ausgabe: Dort steht bei Prüfungen das Ergebnis.
fn reason(stdout: &str, stderr: &str) -> String {
    let text = format!("{}\n{}", stdout.trim(), stderr.trim());
    let text = text.trim();
    if text.is_empty() {
        return "ohne Begründung".into();
    }
    let skip = text.chars().count().saturating_sub(MAX_REASON);
    let tail: String = text.chars().skip(skip).collect();
    if skip > 0 {
        format!("… {tail}")
    } else {
        tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begruendung_behaelt_das_ende() {
        assert_eq!(reason(" ", ""), "ohne Begründung");
        assert_eq!(reason("a\n", "b\n"), "a\nb");
        let long = reason(&"x".repeat(5_000), "Ende");
        assert!(long.starts_with("… x") && long.ends_with("Ende"));
        assert!(long.chars().count() < 2_100);
    }
}
