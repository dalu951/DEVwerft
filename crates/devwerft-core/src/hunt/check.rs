//! Prüft einen einzelnen Stand: auspacken, einrichten, Befehl ausführen.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Activity, Reason, Verdict};
use crate::care::DirRunner;
use crate::ciwatch::log_excerpt;
use crate::copies::{program_in, replace_files};
use crate::ecc::{CommandOutput, RunError};
use crate::flow::tool_missing;
use crate::git::{Repo, Stage};

const MAX_OUTPUT: usize = 4000;

/// Ändert sich eine davon, stimmen die installierten Pakete nicht mehr.
const MANIFESTS: [&str; 18] = [
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    ".npmrc",
    "pyproject.toml",
    "uv.lock",
    "poetry.lock",
    "requirements.txt",
    "composer.json",
    "composer.lock",
    "Gemfile",
    "Gemfile.lock",
    "go.sum",
];

pub(super) struct Examined {
    pub verdict: Verdict,
    pub reason: Option<Reason>,
    pub output: String,
}

fn unclear(reason: Reason, output: &str) -> Examined {
    Examined {
        verdict: Verdict::Unclear,
        reason: Some(reason),
        output: excerpt(output),
    }
}

fn excerpt(output: &str) -> String {
    log_excerpt(output.trim(), MAX_OUTPUT)
}

/// Der Ordner, in dem die Stände nacheinander liegen.
pub(super) struct Room<'a, R: DirRunner> {
    pub repo: &'a Repo,
    pub project: &'a Path,
    /// Lage des Projekts im Repository.
    pub prefix: PathBuf,
    pub stage: Stage,
    pub runner: &'a R,
    pub cancel: &'a AtomicBool,
    pub setup: Vec<Vec<String>>,
    pub check: Vec<String>,
    pub carry: Vec<String>,
    pub message: Option<String>,
    /// Fingerabdruck der Paketlisten, für die die Einrichtung zuletzt lief.
    pub ready: Option<String>,
}

impl<R: DirRunner> Room<'_, R> {
    pub fn examine(&mut self, id: &str, on: &mut dyn FnMut(Activity)) -> Examined {
        on(Activity::LayingOut);
        let dir = self.stage.tree().join(&self.prefix);
        if let Err(problem) = self.lay_out(id, &dir) {
            self.ready = None;
            return unclear(Reason::Checkout, &problem);
        }
        if let Err(failed) = self.set_up(id, &dir, on) {
            return failed;
        }
        on(Activity::Checking);
        self.judge(&dir)
    }

    fn lay_out(&mut self, id: &str, dir: &Path) -> Result<(), String> {
        let tree = self.stage.tree();
        if !self.prefix.as_os_str().is_empty() {
            let prefix = self.prefix.to_string_lossy();
            if prefix != "." {
                crate::git::contained_path(&tree, &prefix)
                    .map_err(|_| "Eine mitgenommene Datei passt hier nicht hin.".to_string())?;
            }
        }
        // Mitgenommenes zählt nicht als verschwunden, siehe unten.
        for path in &self.carry {
            let Ok(target) = crate::git::contained_path(dir, path) else {
                continue;
            };
            if target.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
                let _ = std::fs::remove_file(target);
            }
        }
        let lost = self
            .repo
            .lay_out(&self.stage, id)
            .map_err(|e| e.to_string())?;
        if lost {
            // Vielleicht waren es Pakete, die dieser Stand nicht ausschließt.
            self.ready = None;
        }
        if !dir.is_dir() {
            return Err("Den Ordner des Projekts gab es hier noch nicht.".into());
        }
        match replace_files(self.project, dir, &self.carry) {
            Ok(true) => Ok(()),
            Ok(false) => Err("Eine mitgenommene Datei passt hier nicht hin.".into()),
            Err(err) => Err(err.to_string()),
        }
    }

    fn set_up(
        &mut self,
        id: &str,
        dir: &Path,
        on: &mut dyn FnMut(Activity),
    ) -> Result<(), Examined> {
        if self.setup.is_empty() {
            return Ok(());
        }
        // Auch eigene Skripte, die der Befehl nennt.
        let named: Vec<&str> = self
            .setup
            .iter()
            .flatten()
            .map(|word| word.trim_start_matches("./"))
            .collect();
        let state = self
            .repo
            .fingerprint(id, |path| {
                let name = path.rsplit('/').next().unwrap_or(path);
                MANIFESTS.contains(&name)
                    || named
                        .iter()
                        .any(|word| Path::new(path) == self.prefix.join(word))
            })
            .map_err(|e| unclear(Reason::Checkout, &e.to_string()))?;
        if self.ready.as_ref() == Some(&state) {
            return Ok(());
        }
        self.ready = None;
        on(Activity::SettingUp);
        for words in &self.setup {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(unclear(Reason::Setup, ""));
            }
            match self.launch(dir, words) {
                Ok(out) if out.success => {}
                Ok(out) => return Err(unclear(Reason::Setup, &all(&out))),
                Err(RunError::NotFound(_)) => {
                    return Err(unclear(Reason::Missing, &missing(&words[0])));
                }
                Err(RunError::Io(text) | RunError::TimedOut(text)) => {
                    return Err(unclear(Reason::Setup, &text));
                }
            }
        }
        self.ready = Some(state);
        Ok(())
    }

    fn judge(&self, dir: &Path) -> Examined {
        let out = match self.launch(dir, &self.check) {
            Ok(out) => out,
            Err(RunError::NotFound(_)) => {
                return unclear(Reason::Missing, &missing(&self.check[0]));
            }
            Err(RunError::TimedOut(text)) => return unclear(Reason::TimedOut, &text),
            Err(RunError::Io(text)) => return unclear(Reason::Missing, &text),
        };
        if out.success {
            return Examined {
                verdict: Verdict::Good,
                reason: None,
                output: String::new(),
            };
        }
        let text = all(&out);
        match &self.message {
            Some(message) if !text.contains(message.as_str()) => {
                unclear(Reason::OtherMessage, &text)
            }
            None if tool_missing(&text) || script_missing(&text) => unclear(Reason::Missing, &text),
            _ => Examined {
                verdict: Verdict::Bad,
                reason: None,
                output: excerpt(&text),
            },
        }
    }

    fn launch(&self, dir: &Path, words: &[String]) -> Result<CommandOutput, RunError> {
        let (program, args) = words
            .split_first()
            .ok_or_else(|| RunError::NotFound(String::new()))?;
        let program = program_in(dir, program);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.runner.run_in(dir, &program, &args)
    }
}

fn all(out: &CommandOutput) -> String {
    format!("{}\n{}", out.stdout.trim(), out.stderr.trim())
}

fn missing(program: &str) -> String {
    format!("{program} ist nicht installiert oder nicht im PATH.")
}

/// Alte Stände kennen das Skript vielleicht noch nicht. Das ist nicht der
/// gesuchte Fehler.
fn script_missing(output: &str) -> bool {
    [
        "Missing script:",
        "ERR_PNPM_NO_SCRIPT",
        "Couldn't find a script named",
        "error: no test target named",
    ]
    .iter()
    .any(|needle| output.contains(needle))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct NoopRunner;
    impl DirRunner for NoopRunner {
        fn run_in(&self, _: &Path, _: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
            Ok(CommandOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    #[test]
    #[cfg(unix)]
    fn lay_out_loescht_nichts_durch_symlink_eltern() {
        let project = tempfile::tempdir().unwrap();
        let stage_dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join(".env");
        std::fs::write(&victim, "behalten").unwrap();

        let repo = Repo::init(project.path()).unwrap();
        repo.set_identity("Test", "test@example.org").unwrap();
        std::fs::write(project.path().join("a.txt"), "a\n").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        let sha = repo.commit("init").unwrap();

        let stage = Stage::new(stage_dir.path()).unwrap();
        std::os::unix::fs::symlink(outside.path(), stage.tree().join("sub")).unwrap();
        let dir = stage.tree().to_path_buf();
        let cancel = AtomicBool::new(false);
        let runner = NoopRunner;
        let mut room = Room {
            repo: &repo,
            project: project.path(),
            prefix: PathBuf::new(),
            stage,
            runner: &runner,
            cancel: &cancel,
            setup: Vec::new(),
            check: Vec::new(),
            carry: vec!["sub/.env".into()],
            message: None,
            ready: None,
        };
        let _ = room.lay_out(&sha, &dir);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "behalten");
    }
}
