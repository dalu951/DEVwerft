//! Programme so ausführen, dass ein unbeaufsichtigter Lauf nie hängen bleibt:
//! mit Zeitgrenze, ohne Eingabe, abbrechbar und ohne Installationsskripte
//! fremder Pakete.

use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::care::{Apart, DirRunner, Ecosystem, PackageGate, detect_projects, npm};
use crate::ecc::{CommandOutput, RunError};
use crate::flow::{Check, CheckOutcome, CheckResult, Checker, FlowError, SystemChecker};
use crate::sandbox::{self, Job, Stopped};

#[derive(Clone)]
pub struct PatientRunner {
    cancel: Arc<AtomicBool>,
    limit: Duration,
    reads: Vec<PathBuf>,
}

impl PatientRunner {
    pub fn new(cancel: Arc<AtomicBool>, limit: Duration) -> Self {
        Self {
            cancel,
            limit,
            reads: Vec::new(),
        }
    }

    /// Programme dürfen `dir` zusätzlich zu ihrem Ordner lesen.
    pub fn reading(mut self, dir: PathBuf) -> Self {
        self.reads.push(dir);
        self
    }
}

fn start_error(program: &str, err: &std::io::Error) -> RunError {
    if err.kind() == std::io::ErrorKind::NotFound {
        RunError::NotFound(program.to_string())
    } else {
        RunError::Io(err.to_string())
    }
}

fn span(limit: Duration) -> String {
    match limit.as_secs() {
        60 => "1 Minute".into(),
        secs if secs > 60 && secs % 60 == 0 => format!("{} Minuten", secs / 60),
        secs => format!("{secs} Sekunden"),
    }
}

impl DirRunner for PatientRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let found = crate::harness::resolve(program);
        // Tests und Builds führen aus, was ein Agent geschrieben hat.
        let mut command = sandbox::command(&Job {
            program: &found.name,
            args: &found.args(args.iter().cloned()),
            workdir: dir,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &self.reads,
        })
        .map_err(|err| start_error(program, &err))?;
        command
            // Testläufer warten sonst auf Änderungen, statt zu enden.
            .env("CI", "true")
            // Fremde Pakete dürfen beim Installieren nichts ausführen.
            .env("npm_config_ignore_scripts", ignore_scripts(&args))
            .env("npm_config_audit", "false")
            .env("npm_config_fund", "false");
        if ignore_scripts(&args) == "true" {
            // Yarn hört nicht auf die Angabe für npm: Yarn 1 und ab Yarn 2.
            command
                .env("YARN_IGNORE_SCRIPTS", "true")
                .env("YARN_ENABLE_SCRIPTS", "false");
        }
        let done = sandbox::finish(command, None, self.limit, &self.cancel)
            .map_err(|err| start_error(program, &err))?;
        let mut stderr = done.stderr;
        match done.stopped {
            Some(Stopped::Cancelled) => stderr.push_str("\nAngehalten."),
            Some(Stopped::TimedOut) => {
                return Err(RunError::TimedOut(format!(
                    "{}\n{stderr}\nNach {} abgebrochen: `{program} {}` wurde nicht fertig. \
                     The command must exit on its own (no watch mode, no server, no endless loop).",
                    done.stdout,
                    span(self.limit),
                    args.join(" ")
                )));
            }
            None => {}
        }
        Ok(CommandOutput {
            success: done.success,
            stdout: done.stdout,
            stderr,
        })
    }

    fn run_apart(
        &self,
        place: &Apart<'_>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        crate::care::run_apart(place, program, args, &self.cancel)
    }
}

/// Beim Installieren bleiben Skripte aus. Beim Start eines Projektskripts würde
/// npm damit aber auch `pretest` und `prebuild` still übergehen, und erzeugte
/// Dateien fehlten.
fn ignore_scripts(args: &[String]) -> &'static str {
    if args.first().is_some_and(|a| a == "run") {
        "false"
    } else {
        "true"
    }
}

/// Prüfungen, die vorher fehlende Bausteine installieren. Der Agent selbst
/// darf keine Befehle ausführen, trägt neue Bausteine also nur ein.
pub struct ReadyChecker<'a, R: DirRunner + Clone> {
    root: PathBuf,
    runner: R,
    inner: SystemChecker<'a, R>,
    gate: Option<PackageGate<'a>>,
    seen: Cell<Option<u64>>,
}

impl<'a, R: DirRunner + Clone> ReadyChecker<'a, R> {
    pub fn new(root: &Path, runner: R) -> Self {
        Self {
            root: root.to_path_buf(),
            inner: SystemChecker::new(root, runner.clone()),
            runner,
            gate: None,
            seen: Cell::new(None),
        }
    }

    /// Hält neue Pakete an, bis sie geprüft sind.
    pub fn guarded(mut self, gate: Option<PackageGate<'a>>) -> Self {
        self.gate = gate;
        self
    }

    /// Eine neue Arbeit beginnt: Was jetzt da ist, gilt nicht mehr als neu.
    pub fn begin(&self) {
        if let Some(gate) = &self.gate {
            gate.rebase();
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

    /// Holt möglichst nur Versionen, die die Wartefrist hinter sich haben. Geht
    /// das nicht auf, urteilt die Schranke über das, was npm sonst wählt.
    fn install_in(&self, dir: &Path, tool: &str) -> Result<CommandOutput, RunError> {
        let limit = self.gate.as_ref().and_then(PackageGate::install_limit);
        if let Some(limit) = limit.filter(|_| tool == "npm") {
            let out = npm(&self.runner, dir, &["install", &limit])?;
            if out.success {
                return Ok(out);
            }
        }
        if tool == "npm" {
            return npm(&self.runner, dir, &["install"]);
        }
        self.runner.run_in(dir, tool, &["install"])
    }

    /// Installiert nur, wenn sich seit dem letzten Mal etwas geändert hat.
    fn install(&self) -> Result<(), String> {
        let projects = self.node_projects();
        if projects.is_empty() || self.seen.get() == Some(self.fingerprint(&projects)) {
            return Ok(());
        }
        for (dir, tool) in &projects {
            match self.install_in(dir, tool) {
                Ok(out) if out.success => {}
                Ok(out) => return Err(format!("{}\n{}", out.stdout, out.stderr)),
                // Ohne das Werkzeug meldet die Prüfung selbst „nicht verfügbar“.
                Err(RunError::NotFound(_)) => return Ok(()),
                Err(RunError::Io(err) | RunError::TimedOut(err)) => return Err(err),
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

impl<R: DirRunner + Clone> Checker for ReadyChecker<'_, R> {
    fn gate(&self) -> Result<Option<CheckResult>, FlowError> {
        let Some(gate) = &self.gate else {
            return Ok(None);
        };
        // Erfundene Namen fallen schon vor der Installation auf.
        if let Some(stopped) = gate.names()? {
            return Ok(Some(stopped));
        }
        // Scheitert die Installation, meldet das gleich die erste Prüfung.
        let _ = self.install();
        gate.check(&self.runner)
    }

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
                count: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    #[cfg(unix)]
    use std::time::Instant;

    #[cfg(unix)]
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
        let result = runner(300).run_in(dir.path(), "sh", &["-c", "sleep 30 & echo da; sleep 30"]);
        let Err(RunError::TimedOut(text)) = result else {
            panic!("{result:?}");
        };
        assert!(text.starts_with("da"));
        assert!(text.contains("wurde nicht fertig"));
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
                &[
                    "-c",
                    "echo $CI-$npm_config_ignore_scripts-$YARN_IGNORE_SCRIPTS-$YARN_ENABLE_SCRIPTS",
                ],
            )
            .unwrap();
        assert!(out.success);
        assert_eq!(out.stdout.trim(), "true-true-true-false");
        assert_eq!(span(Duration::from_secs(60)), "1 Minute");
        assert_eq!(span(Duration::from_secs(1800)), "30 Minuten");
        assert_eq!(span(Duration::from_secs(90)), "90 Sekunden");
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

    #[test]
    fn projektskripte_behalten_vorbereitung_installationen_nicht() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(ignore_scripts(&args(&["run", "test"])), "false");
        assert_eq!(ignore_scripts(&args(&["install"])), "true");
        assert_eq!(ignore_scripts(&args(&["update", "run"])), "true");
        assert_eq!(ignore_scripts(&[]), "true");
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
