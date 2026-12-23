//! Programme so ausführen, dass ein unbeaufsichtigter Lauf nie hängen bleibt:
//! mit Zeitgrenze, ohne Eingabe, abbrechbar und ohne Installationsskripte
//! fremder Pakete.

use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::care::{DirRunner, Ecosystem, detect_projects};
use crate::ecc::{CommandOutput, RunError};
use crate::flow::{Check, CheckOutcome, CheckResult, Checker, SystemChecker};
use crate::sandbox::{self, Job};
use crate::storage::read_capped;

const MAX_OUTPUT: usize = 1024 * 1024;
const TICK: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub struct PatientRunner {
    cancel: Arc<AtomicBool>,
    limit: Duration,
}

impl PatientRunner {
    pub fn new(cancel: Arc<AtomicBool>, limit: Duration) -> Self {
        Self { cancel, limit }
    }
}

fn program_name(program: &str) -> String {
    if cfg!(windows) && matches!(program, "npm" | "pnpm" | "yarn") {
        format!("{program}.cmd")
    } else {
        program.to_string()
    }
}

fn start_error(program: &str, err: &std::io::Error) -> RunError {
    if err.kind() == std::io::ErrorKind::NotFound {
        RunError::NotFound(program.to_string())
    } else {
        RunError::Io(err.to_string())
    }
}

/// Beendet das Programm samt allem, was es gestartet hat.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stderr(Stdio::null())
        .status();
    #[cfg(windows)]
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
}

impl DirRunner for PatientRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let io = |e: std::io::Error| RunError::Io(e.to_string());
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        // Tests und Builds führen aus, was ein Agent geschrieben hat.
        let mut command = sandbox::command(&Job {
            program: &program_name(program),
            args: &args,
            workdir: dir,
            harness: None,
            read_only: false,
        })
        .map_err(|err| start_error(program, &err))?;
        command
            // Testläufer warten sonst auf Änderungen, statt zu enden.
            .env("CI", "true")
            // Fremde Pakete dürfen beim Installieren nichts ausführen.
            .env("npm_config_ignore_scripts", "true")
            .env("npm_config_audit", "false")
            .env("npm_config_fund", "false")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| start_error(program, &err))?;
        let stdout = child.stdout.take().expect("stdout ist umgeleitet");
        let stderr = child.stderr.take().expect("stderr ist umgeleitet");
        let out = std::thread::spawn(move || read_capped(stdout, MAX_OUTPUT));
        let err = std::thread::spawn(move || read_capped(stderr, MAX_OUTPUT));
        let started = Instant::now();
        let mut stopped = None;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(io)? {
                break status;
            }
            if stopped.is_none() {
                if self.cancel.load(Ordering::Relaxed) {
                    stopped = Some("Angehalten.".to_string());
                } else if started.elapsed() > self.limit {
                    stopped = Some(format!(
                        "Nach {} Sekunden abgebrochen: `{program} {}` wurde nicht fertig. \
                         The command must exit on its own (no watch mode, no server).",
                        self.limit.as_secs(),
                        args.join(" ")
                    ));
                }
                if stopped.is_some() {
                    stop(&mut child);
                }
            }
            std::thread::sleep(TICK);
        };
        // Übrig gebliebene Kindprozesse würden die Ausgabe offen halten.
        #[cfg(unix)]
        stop(&mut child);
        let stdout = out.join().unwrap_or_default();
        let mut stderr = err.join().unwrap_or_default();
        if let Some(reason) = &stopped {
            stderr.push_str(&format!("\n{reason}"));
        }
        Ok(CommandOutput {
            success: status.success() && stopped.is_none(),
            stdout,
            stderr,
        })
    }
}

/// Prüfungen, die vorher fehlende Bausteine installieren. Der Agent selbst
/// darf keine Befehle ausführen, trägt neue Bausteine also nur ein.
pub struct ReadyChecker<R: DirRunner + Clone> {
    root: PathBuf,
    runner: R,
    inner: SystemChecker<R>,
    seen: Cell<Option<u64>>,
}

impl<R: DirRunner + Clone> ReadyChecker<R> {
    pub fn new(root: &Path, runner: R) -> Self {
        Self {
            root: root.to_path_buf(),
            inner: SystemChecker::new(root, runner.clone()),
            runner,
            seen: Cell::new(None),
        }
    }

    fn node_projects(&self) -> Vec<(PathBuf, &'static str)> {
        detect_projects(&self.root)
            .into_iter()
            .filter_map(|p| {
                let tool = match p.ecosystem {
                    Ecosystem::Npm => "npm",
                    Ecosystem::Pnpm => "pnpm",
                    Ecosystem::Yarn => "yarn",
                    _ => return None,
                };
                Some((self.root.join(&p.dir), tool))
            })
            .filter(|(dir, _)| has_dependencies(dir))
            .collect()
    }

    fn fingerprint(&self, projects: &[(PathBuf, &'static str)]) -> u64 {
        let mut hash = DefaultHasher::new();
        for (dir, _) in projects {
            dir.join("node_modules").is_dir().hash(&mut hash);
            for file in [
                "package.json",
                "package-lock.json",
                "pnpm-lock.yaml",
                "yarn.lock",
            ] {
                fs::read(dir.join(file)).unwrap_or_default().hash(&mut hash);
            }
        }
        hash.finish()
    }

    /// Installiert nur, wenn sich seit dem letzten Mal etwas geändert hat.
    fn install(&self) -> Result<(), String> {
        let projects = self.node_projects();
        if projects.is_empty() || self.seen.get() == Some(self.fingerprint(&projects)) {
            return Ok(());
        }
        for (dir, tool) in &projects {
            match self.runner.run_in(dir, tool, &["install"]) {
                Ok(out) if out.success => {}
                Ok(out) => return Err(format!("{}\n{}", out.stdout, out.stderr)),
                // Ohne das Werkzeug meldet die Prüfung selbst „nicht verfügbar“.
                Err(RunError::NotFound(_)) => return Ok(()),
                Err(RunError::Io(err)) => return Err(err),
            }
        }
        self.seen.set(Some(self.fingerprint(&projects)));
        Ok(())
    }
}

pub(crate) fn has_dependencies(dir: &Path) -> bool {
    fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|json| {
            ["dependencies", "devDependencies"]
                .iter()
                .any(|k| json[k].as_object().is_some_and(|o| !o.is_empty()))
        })
}

impl<R: DirRunner + Clone> Checker for ReadyChecker<R> {
    fn checks(&self) -> Vec<Check> {
        self.inner.checks()
    }

    fn run(&self, check: &Check) -> CheckResult {
        match self.install() {
            Ok(()) => self.inner.run(check),
            Err(output) => CheckResult {
                name: check.name.clone(),
                outcome: CheckOutcome::Failed,
                output: format!("Installing the dependencies failed:\n{}", output.trim()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn runner(limit: u64) -> PatientRunner {
        PatientRunner::new(
            Arc::new(AtomicBool::new(false)),
            Duration::from_millis(limit),
        )
    }

    #[cfg(unix)]
    #[test]
    fn haengende_programme_werden_samt_kindern_beendet() {
        let dir = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let out = runner(300)
            .run_in(dir.path(), "sh", &["-c", "sleep 30 & echo da; sleep 30"])
            .unwrap();
        assert!(!out.success);
        assert!(out.stdout.contains("da"));
        assert!(out.stderr.contains("wurde nicht fertig"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn umgebung_ergebnis_und_abbruch() {
        let dir = tempfile::tempdir().unwrap();
        let out = runner(10_000)
            .run_in(
                dir.path(),
                "sh",
                &["-c", "echo $CI-$npm_config_ignore_scripts"],
            )
            .unwrap();
        assert!(out.success);
        assert_eq!(out.stdout.trim(), "true-true");
        assert!(matches!(
            runner(1000).run_in(dir.path(), "gibt-es-nicht-xyz", &[]),
            Err(RunError::NotFound(_))
        ));
        let stopped = PatientRunner::new(Arc::new(AtomicBool::new(true)), Duration::from_secs(60));
        assert!(
            !stopped
                .run_in(dir.path(), "sleep", &["30"])
                .unwrap()
                .success
        );
    }

    #[derive(Clone, Default)]
    struct Recorder {
        calls: Rc<RefCell<Vec<String>>>,
        fail_install: bool,
    }

    impl DirRunner for Recorder {
        fn run_in(
            &self,
            dir: &Path,
            program: &str,
            args: &[&str],
        ) -> Result<CommandOutput, RunError> {
            self.calls
                .borrow_mut()
                .push(format!("{program} {}", args.join(" ")));
            let install = args == ["install"];
            if install {
                fs::create_dir_all(dir.join("node_modules")).unwrap();
            }
            Ok(CommandOutput {
                success: !(install && self.fail_install),
                stdout: String::new(),
                stderr: "E404".into(),
            })
        }
    }

    #[test]
    fn installiert_bausteine_nur_bei_aenderungen() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("package.json");
        fs::write(&manifest, r#"{"scripts":{"test":"node --test"}}"#).unwrap();
        fs::write(dir.path().join("package-lock.json"), "{}").unwrap();
        let runner = Recorder::default();
        let checker = ReadyChecker::new(dir.path(), runner.clone());
        let check = checker.checks().remove(0);
        checker.run(&check);
        assert_eq!(*runner.calls.borrow(), ["npm run test"]);

        fs::write(
            &manifest,
            r#"{"scripts":{"test":"node --test"},"dependencies":{"a":"1"}}"#,
        )
        .unwrap();
        checker.run(&check);
        checker.run(&check);
        assert_eq!(
            runner.calls.borrow()[1..],
            ["npm install", "npm run test", "npm run test"]
        );
    }

    #[test]
    fn gescheiterte_installation_geht_als_fehler_an_den_agenten() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("package.json"),
            r#"{"scripts":{"test":"x"},"devDependencies":{"gibtsnicht":"1"}}"#,
        )
        .unwrap();
        fs::write(dir.path().join("package-lock.json"), "{}").unwrap();
        let checker = ReadyChecker::new(
            dir.path(),
            Recorder {
                fail_install: true,
                ..Recorder::default()
            },
        );
        let result = checker.run(&checker.checks()[0]);
        assert!(result.failed());
        assert!(result.output.contains("E404"));
    }
}
