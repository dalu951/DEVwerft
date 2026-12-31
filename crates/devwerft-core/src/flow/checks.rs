//! Prüfungen, die Devwerft selbst ausführt, statt dem Agenten zu glauben:
//! Tests, Lint, Typprüfung und Build je nach Projektart. Erkannt wird über die
//! Manifeste der Repo-Pflege (`care::detect_projects`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::FlowError;
use crate::care::{DirRunner, Ecosystem, PackageGate, detect_projects};
use crate::ecc::RunError;

use crate::ciwatch::log_excerpt;
use crate::copies::{Gap, Supplier, Supply};
use crate::proof::{Count, count};

/// So beginnt der Name des Ergebnisses der Paket-Schranke.
pub(crate) const GATE_NAME: &str = "Neue Pakete";

const MAX_OUTPUT: usize = 8000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckKind {
    Test,
    Lint,
    Types,
    Build,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// Für Menschen, z. B. „Tests (Rust)“.
    pub name: String,
    pub kind: CheckKind,
    pub dir: PathBuf,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckOutcome {
    Passed,
    Failed,
    /// Werkzeug fehlt auf diesem Rechner, z. B. Clippy oder pytest.
    Unavailable,
    /// Nicht fertig geworden und deshalb beendet, siehe [`super::CheckLimit`].
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckResult {
    pub name: String,
    pub outcome: CheckOutcome,
    /// Fehlerstellen und Ende der Ausgabe, für den Agenten und zum Nachlesen.
    pub output: String,
    /// Wie viele Tests liefen, soweit die Ausgabe es verrät.
    pub count: Option<Count>,
}

impl CheckResult {
    /// Hat die Schranke für neue Pakete angehalten?
    pub(super) fn stops_packages(&self) -> bool {
        self.failed() && self.name.starts_with(GATE_NAME)
    }

    pub fn failed(&self) -> bool {
        matches!(self.outcome, CheckOutcome::Failed | CheckOutcome::TimedOut)
    }

    pub fn timed_out(&self) -> bool {
        self.outcome == CheckOutcome::TimedOut
    }

    /// Name für Meldungen, mit dem Hinweis auf das Zeitlimit.
    pub(crate) fn label(&self) -> String {
        if self.timed_out() {
            format!("{} (Zeitlimit erreicht)", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// Führt Prüfungen aus. Austauschbar, damit der Ablauf ohne echte Werkzeuge
/// getestet werden kann.
pub trait Checker {
    fn checks(&self) -> Vec<Check>;
    fn run(&self, check: &Check) -> CheckResult;
    /// Läuft vor allen Prüfungen: Sind seit Beginn Pakete dazugekommen, und
    /// dürfen sie hinein (ADR-0052)? Scheitert das, darf keine Prüfung starten,
    /// sie würde den Code der Pakete ausführen. `None`, wenn nichts neu ist.
    fn gate(&self) -> Result<Option<CheckResult>, FlowError> {
        Ok(None)
    }
    /// Spielt in einer Arbeitskopie die Pakete ein, ohne die keine Prüfung
    /// etwas aussagt (ADR-0095). Läuft nach [`Checker::gate`]. Hat sich nichts
    /// geändert, geschieht nichts.
    fn supply(&self) -> Supply {
        Supply::default()
    }
    /// Was jetzt da ist, gilt für [`Checker::gate`] nicht mehr als neu.
    fn accept_present(&self) {}
}

pub struct SystemChecker<'a, R: DirRunner> {
    root: PathBuf,
    runner: R,
    gate: Option<PackageGate<'a>>,
    supplier: Option<Supplier>,
}

impl<'a, R: DirRunner> SystemChecker<'a, R> {
    pub fn new(root: &Path, runner: R) -> Self {
        Self {
            root: root.to_path_buf(),
            runner,
            gate: None,
            supplier: None,
        }
    }

    /// Hält neue Pakete an, bis sie geprüft sind.
    pub fn guarded(mut self, gate: PackageGate<'a>) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Der Ordner ist eine Arbeitskopie, ihr fehlen noch die Pakete.
    pub fn supplied(mut self, supplier: Supplier) -> Self {
        self.supplier = Some(supplier);
        self
    }
}

impl<R: DirRunner> Checker for SystemChecker<'_, R> {
    fn gate(&self) -> Result<Option<CheckResult>, FlowError> {
        match &self.gate {
            Some(gate) => gate.check(&self.runner),
            None => Ok(None),
        }
    }

    fn accept_present(&self) {
        if let Some(gate) = &self.gate {
            gate.rebase();
        }
    }

    fn supply(&self) -> Supply {
        let Some(supplier) = &self.supplier else {
            return Supply::default();
        };
        if let Some(why) = self.gate.as_ref().and_then(PackageGate::inherited) {
            return Supply {
                gaps: vec![Gap::everywhere(why)],
                broken: Vec::new(),
            };
        }
        let limit = self.gate.as_ref().and_then(PackageGate::install_limit);
        let before = limit.as_deref().and_then(|l| l.strip_prefix("--before="));
        supplier.supply(&self.root, &self.runner, before)
    }

    fn checks(&self) -> Vec<Check> {
        detect_checks(&self.root)
    }

    fn run(&self, check: &Check) -> CheckResult {
        let args: Vec<&str> = check.args.iter().map(String::as_str).collect();
        let (outcome, mut output) = match self.runner.run_in(&check.dir, &check.program, &args) {
            Err(RunError::NotFound(program)) => (
                CheckOutcome::Unavailable,
                format!("{program} ist nicht installiert."),
            ),
            Err(RunError::Io(err)) => (CheckOutcome::Failed, err),
            Err(RunError::TimedOut(output)) => (CheckOutcome::TimedOut, output.trim().to_string()),
            Ok(out) => {
                let text = format!("{}\n{}", out.stdout, out.stderr);
                let outcome = if out.success {
                    CheckOutcome::Passed
                } else if tool_missing(&text) {
                    CheckOutcome::Unavailable
                } else {
                    CheckOutcome::Failed
                };
                (outcome, text.trim().to_string())
            }
        };
        // Vor dem Kürzen, sonst fehlten Zeilen in der Summe.
        let count = (check.kind == CheckKind::Test)
            .then(|| count(&output))
            .flatten();
        if output.chars().count() > MAX_OUTPUT {
            output = log_excerpt(&output, MAX_OUTPUT);
        }
        if outcome == CheckOutcome::Failed
            && let Some(note) = self.supplier.as_ref().and_then(|s| s.unbuilt(check))
        {
            output = format!("{output}\n\n{note}");
        }
        CheckResult {
            name: check.name.clone(),
            outcome,
            output,
            count,
        }
    }
}

/// Zusatz für die Schlussmeldung, wenn eine Prüfung am Zeitlimit scheitert.
pub(crate) fn limit_hint(failures: &[CheckResult]) -> &'static str {
    if failures.iter().any(CheckResult::timed_out) {
        ". Braucht eine Prüfung immer so lange, erhöhe das Zeitlimit unter „Einrichtung“."
    } else {
        ""
    }
}

/// Typische Meldungen, wenn ein Zusatzwerkzeug fehlt. Dann ist die Prüfung
/// nicht fehlgeschlagen, sondern hier nicht möglich.
pub(crate) fn tool_missing(output: &str) -> bool {
    [
        "no such command: `clippy`",
        "no such command: clippy",
        "No module named pytest",
        "'clippy' is not installed",
    ]
    .iter()
    .any(|needle| output.contains(needle))
}

/// Erkennt die Prüfungen eines Repositorys.
pub fn detect_checks(root: &Path) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut cargo_done = false;
    for project in detect_projects(root) {
        let dir = root.join(&project.dir);
        let place = if project.dir.is_empty() {
            String::new()
        } else {
            format!(", {}", project.dir)
        };
        let mut add = |name: &str, kind, program: &str, args: &[&str]| {
            checks.push(Check {
                name: format!("{name}{place}"),
                kind,
                dir: dir.clone(),
                program: program.to_string(),
                args: args.iter().map(|a| a.to_string()).collect(),
            });
        };
        match project.ecosystem {
            Ecosystem::Cargo => {
                // Ein Workspace an der Wurzel deckt alle Mitglieder ab.
                if cargo_done {
                    continue;
                }
                cargo_done = project.dir.is_empty();
                add(
                    "Tests (Rust)",
                    CheckKind::Test,
                    "cargo",
                    &["test", "--workspace", "--quiet"],
                );
                add(
                    "Lint (Clippy)",
                    CheckKind::Lint,
                    "cargo",
                    &[
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--quiet",
                        "--",
                        "-D",
                        "warnings",
                    ],
                );
            }
            Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn => {
                let tool = match project.ecosystem {
                    Ecosystem::Pnpm => "pnpm",
                    Ecosystem::Yarn => "yarn",
                    _ => "npm",
                };
                for (script, kind, name) in node_scripts(&dir) {
                    add(name, kind, tool, &["run", script]);
                }
            }
            Ecosystem::Go => {
                add("Tests (Go)", CheckKind::Test, "go", &["test", "./..."]);
                add("Lint (go vet)", CheckKind::Lint, "go", &["vet", "./..."]);
            }
            Ecosystem::Python => {
                add(
                    "Tests (Python)",
                    CheckKind::Test,
                    &python(&dir),
                    &["-m", "pytest", "-q"],
                );
            }
            Ecosystem::Composer | Ecosystem::Bundler => {}
        }
    }
    checks
}

/// Das Python des Projekts: Nur in seiner eigenen Umgebung liegen seine Pakete.
fn python(dir: &Path) -> String {
    let (own, common) = if cfg!(windows) {
        (".venv/Scripts/python.exe", "python")
    } else {
        (".venv/bin/python", "python3")
    };
    let own = dir.join(own);
    if own.is_file() {
        own.display().to_string()
    } else {
        common.to_string()
    }
}

/// Bekannte Skripte aus `package.json`, in sinnvoller Reihenfolge. Das
/// npm-Platzhalter-Testskript zählt nicht.
fn node_scripts(dir: &Path) -> Vec<(&'static str, CheckKind, &'static str)> {
    const KNOWN: [(&str, CheckKind, &str); 5] = [
        ("check", CheckKind::Types, "Typprüfung (Node)"),
        ("typecheck", CheckKind::Types, "Typprüfung (Node)"),
        ("lint", CheckKind::Lint, "Lint (Node)"),
        ("test", CheckKind::Test, "Tests (Node)"),
        ("build", CheckKind::Build, "Build (Node)"),
    ];
    let Some(scripts) = fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v.get("scripts").cloned())
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut has_types = false;
    for (script, kind, name) in KNOWN {
        let Some(command) = scripts.get(script).and_then(Value::as_str) else {
            continue;
        };
        if script == "test" && command.contains("no test specified") {
            continue;
        }
        if kind == CheckKind::Types {
            if has_types {
                continue;
            }
            has_types = true;
        }
        found.push((script, kind, name));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecc::CommandOutput;

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn erkennt_rust_workspace_einmal() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Cargo.toml", "[workspace]\nmembers=[\"a\"]\n");
        write(dir.path(), "Cargo.lock", "");
        write(dir.path(), "a/Cargo.toml", "[package]\nname=\"a\"\n");
        let checks = detect_checks(dir.path());
        let names: Vec<_> = checks.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Tests (Rust)", "Lint (Clippy)"]);
        assert_eq!(checks[0].program, "cargo");
        assert_eq!(checks[0].kind, CheckKind::Test);
    }

    #[test]
    fn nimmt_nur_vorhandene_node_skripte() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"scripts":{"check":"svelte-check","typecheck":"tsc","test":"echo \"Error: no test specified\" && exit 1","build":"vite build","dev":"vite"}}"#,
        );
        write(dir.path(), "package-lock.json", "{}");
        let checks = detect_checks(dir.path());
        let names: Vec<_> = checks.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Typprüfung (Node)", "Build (Node)"]);
        assert_eq!(checks[0].args, ["run", "check"]);
    }

    #[test]
    fn python_nutzt_die_umgebung_des_projekts() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "requirements.txt", "a==1\n");
        let program = || detect_checks(dir.path())[0].program.clone();
        assert!(["python", "python3"].contains(&program().as_str()));
        let own = if cfg!(windows) {
            ".venv/Scripts/python.exe"
        } else {
            ".venv/bin/python"
        };
        write(dir.path(), own, "");
        assert!(Path::new(&program()).is_absolute());
    }

    #[test]
    fn leeres_repo_hat_keine_pruefungen() {
        let dir = tempfile::tempdir().unwrap();
        assert!(detect_checks(dir.path()).is_empty());
    }

    struct Fake(Result<CommandOutput, RunError>);
    impl DirRunner for Fake {
        fn run_in(&self, _: &Path, _: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
            self.0.clone()
        }
    }

    fn check() -> Check {
        Check {
            name: "Lint (Clippy)".into(),
            kind: CheckKind::Lint,
            dir: PathBuf::from("."),
            program: "cargo".into(),
            args: vec![],
        }
    }

    fn out(success: bool, stderr: &str) -> Result<CommandOutput, RunError> {
        Ok(CommandOutput {
            success,
            stdout: String::new(),
            stderr: stderr.into(),
        })
    }

    /// Aus dem ersten Probelauf mit echtem Modell: Bei vielen Tests stand der
    /// Fehler weit vor dem Ende, der Agent sah nur „fail 1“.
    #[test]
    fn fehler_in_langer_ausgabe_erreicht_den_agenten() {
        let mut tap = String::from("TAP version 13\n");
        for i in 1..=200 {
            let state = if i == 13 { "not ok" } else { "ok" };
            tap.push_str(&format!(
                "# Subtest: zeigt error {i}\n{state} {i} - zeigt error {i}\n  ---\n  \
                 duration_ms: 0.1\n  type: 'test'\n"
            ));
            if i == 13 {
                tap.push_str("  error: |-\n    + null\n    - undefined\n");
            }
            tap.push_str("  ...\n");
        }
        tap.push_str("# pass 199\n# fail 1\n");
        let result = SystemChecker::new(Path::new("."), Fake(out(false, &tap))).run(&check());
        let report = crate::flow::prompts::failure_report(&[result]);
        assert!(report.contains("not ok 13 - zeigt error 13"), "{report}");
        assert!(report.contains("- undefined"));
        assert!(report.contains("# fail 1"));
    }

    #[test]
    fn bewertet_ergebnisse() {
        let root = Path::new(".");
        let run = |r| SystemChecker::new(root, Fake(r)).run(&check());
        assert_eq!(run(out(true, "")).outcome, CheckOutcome::Passed);
        let failed = run(out(false, "error[E0425]"));
        assert!(failed.failed());
        assert!(failed.output.contains("E0425"));
        assert_eq!(
            run(out(false, "error: no such command: `clippy`")).outcome,
            CheckOutcome::Unavailable
        );
        assert_eq!(
            run(Err(RunError::NotFound("cargo".into()))).outcome,
            CheckOutcome::Unavailable
        );
        assert_eq!(
            run(Err(RunError::Io("kaputt".into()))).outcome,
            CheckOutcome::Failed
        );
    }
}
