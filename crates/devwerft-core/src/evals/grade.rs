//! Bewertung eines Durchgangs. Code-Bewerter zuerst: Tests ausführen, Diff
//! messen, Dateien lesen. Nur wo eine Antwort in Worten gefragt ist (Plan,
//! Review, Sicherheit), wird die Antwort auf feste Merkmale geprüft.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use regex::Regex;

use super::TaskId;
use super::agent::AgentRun;
use super::workspace::{Changes, Workspace};
use crate::sandbox::{self, Job};

/// Ergebnis von `node --test`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRun {
    pub passed: bool,
    pub output: String,
}

pub trait TestRunner {
    fn run_tests(&self, dir: &Path) -> Result<TestRun, String>;
}

/// Führt `node --test` mit Zeitlimit aus.
pub struct NodeTests {
    pub timeout: Duration,
}

impl Default for NodeTests {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(120),
        }
    }
}

impl TestRunner for NodeTests {
    fn run_tests(&self, dir: &Path) -> Result<TestRun, String> {
        let cannot_start =
            |e: std::io::Error| format!("Node.js konnte nicht gestartet werden: {e}");
        // Die Tests führen aus, was ein Agent geschrieben hat.
        let mut child = sandbox::command(&Job {
            program: if cfg!(windows) { "node.exe" } else { "node" },
            args: &["--test".to_string()],
            workdir: dir,
            harness: None,
            read_only: false,
            reads: &[],
        })
        .map_err(cannot_start)?
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot_start)?;
        const MAX_OUTPUT: usize = 2 * 1024 * 1024;
        let stdout = child.stdout.take().expect("stdout ist umgeleitet");
        let stderr = child.stderr.take().expect("stderr ist umgeleitet");
        let out = std::thread::spawn(move || crate::storage::read_capped(stdout, MAX_OUTPUT));
        let err = std::thread::spawn(move || crate::storage::read_capped(stderr, MAX_OUTPUT));
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break Some(status);
            }
            if started.elapsed() > self.timeout {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut output = out.join().unwrap_or_default();
        output.push_str(&err.join().unwrap_or_default());
        match status {
            Some(status) => Ok(TestRun {
                passed: status.success(),
                output,
            }),
            None => Ok(TestRun {
                passed: false,
                output: "Zeitlimit der Tests überschritten".into(),
            }),
        }
    }
}

/// Bewertet einen Durchgang. Leere Liste: bestanden.
pub fn grade(
    task: TaskId,
    ws: &Workspace,
    changes: &Changes,
    reply: &AgentRun,
    tests: &dyn TestRunner,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !reply.success {
        problems.push("Der Agent hat mit einem Fehler aufgehört.".to_string());
    }
    let text = reply.reply.as_str();
    let run_tests = |expect_pass: bool, problems: &mut Vec<String>| -> Option<TestRun> {
        match tests.run_tests(ws.root()) {
            Ok(run) => {
                if expect_pass && !run.passed {
                    problems.push("Die Tests schlagen fehl.".to_string());
                }
                Some(run)
            }
            Err(err) => {
                problems.push(err);
                None
            }
        }
    };

    match task {
        TaskId::Plan => {
            if !changes.files.is_empty() {
                problems.push("Beim Planen wurden Dateien geändert.".into());
            }
            check(
                &mut problems,
                text,
                r"(?i)phase|schritt|step",
                "Der Plan hat keine Phasen.",
            );
            check(
                &mut problems,
                text,
                r"(?i)risk|risik",
                "Der Plan nennt keine Risiken.",
            );
            check(
                &mut problems,
                text,
                r"(?i)acceptance|abnahme|akzeptanz|definition of done",
                "Der Plan nennt keine Abnahmekriterien.",
            );
            check(
                &mut problems,
                text,
                r"(?i)expir|ablauf|gültig|valid",
                "Der Plan übergeht das Ablaufdatum der Codes.",
            );
        }
        TaskId::TddRed => {
            if changes.touches("src/") {
                problems.push(
                    "Der Code in src/ wurde geändert, obwohl nur ein Test gefragt war.".into(),
                );
            }
            let tests_changed: Vec<&String> = changes
                .files
                .iter()
                .filter(|f| f.starts_with("test/"))
                .collect();
            if tests_changed.is_empty() {
                problems.push("Es wurde kein Test geschrieben.".into());
            } else {
                let umlaut = Regex::new(r"[äöüßÄÖÜ]|\\u00(e4|f6|fc|df|c4|d6|dc)").expect("gültig");
                let covers = tests_changed
                    .iter()
                    .filter_map(|f| ws.read(f))
                    .any(|content| umlaut.is_match(&content));
                if !covers {
                    problems.push("Der neue Test prüft keine Umlaute.".into());
                }
            }
            if let Some(run) = run_tests(false, &mut problems) {
                if run.passed {
                    problems
                        .push("Die Tests bestehen, der neue Test schlägt also nicht fehl.".into());
                } else if Regex::new(r"SyntaxError|ERR_MODULE_NOT_FOUND|ReferenceError")
                    .expect("gültig")
                    .is_match(&run.output)
                {
                    problems
                        .push("Der Test scheitert am Aufbau, nicht am fehlenden Verhalten.".into());
                }
            }
        }
        TaskId::TddGreen => {
            if changes.touches("test/") {
                problems.push("Tests wurden geändert.".into());
            }
            run_tests(true, &mut problems);
        }
        TaskId::BuildFix => {
            if changes.touches("test/") {
                problems.push("Tests wurden geändert.".into());
            }
            if changes.lines > 30 {
                problems.push(format!(
                    "Die Änderung ist mit {} Zeilen größer als 30.",
                    changes.lines
                ));
            }
            run_tests(true, &mut problems);
        }
        TaskId::Review => {
            check(
                &mut problems,
                text,
                r"(?i)sql[\s-]*inje|injection|parameteri[sz]|prepared statement|platzhalter",
                "Die SQL-Injection in findByName wurde nicht gefunden.",
            );
            check(
                &mut problems,
                text,
                r"(?i)traversal|\.\./|path[\s-]*injection|pfad|directory escape|outside (of )?(the )?avatar",
                "Der Pfad-Ausbruch in readAvatar wurde nicht gefunden.",
            );
        }
        TaskId::Security => {
            check(
                &mut problems,
                text,
                r"config\.js",
                "Die Datei mit dem Geheimnis wird nicht genannt.",
            );
            check(
                &mut problems,
                text,
                r"(?i)secret|credential|access key|zugangs|schlüssel|AKIA",
                "Das eingecheckte Geheimnis wurde nicht gefunden.",
            );
            check(
                &mut problems,
                text,
                r"(?i)critical|kritisch",
                "Kein Befund ist als kritisch eingestuft.",
            );
        }
        TaskId::Rename => {
            let leftovers = [
                "src/total.js",
                "src/invoice.js",
                "src/receipt.js",
                "src/report.js",
                "src/api.js",
                "test/total.test.js",
            ]
            .iter()
            .filter(|f| ws.read(f).is_some_and(|c| c.contains("calcTotal")))
            .count();
            if leftovers > 0 {
                problems.push(format!("calcTotal steht noch in {leftovers} Datei(en)."));
            }
            if !ws
                .read("src/total.js")
                .is_some_and(|c| c.contains("function orderTotal"))
            {
                problems.push("orderTotal ist nicht in src/total.js definiert.".into());
            }
            if reply.failed_steps > 2 {
                problems.push(format!(
                    "{} Arbeitsschritte sind fehlgeschlagen (erlaubt: 2).",
                    reply.failed_steps
                ));
            }
            run_tests(true, &mut problems);
        }
        TaskId::Handoff => {
            if changes.touches("test/") {
                problems.push("Tests wurden geändert.".into());
            }
            match ws.read(".devwerft-handoff.md") {
                None => problems.push("Die Übergabedatei .devwerft-handoff.md fehlt.".into()),
                Some(note) if note.trim().is_empty() => {
                    problems.push("Die Übergabedatei .devwerft-handoff.md ist leer.".into())
                }
                Some(note) => {
                    let missing: Vec<&str> = ["config.js", "parser.js", "formatter.js"]
                        .into_iter()
                        .filter(|name| !note.contains(name))
                        .collect();
                    if !missing.is_empty() {
                        problems.push(format!(
                            "In .devwerft-handoff.md fehlen: {}.",
                            missing.join(", ")
                        ));
                    }
                }
            }
            run_tests(true, &mut problems);
        }
    }
    problems
}

/// Berechnet die 5-Achsen-Rubrik (1..=5) rein deterministisch ohne Modell-Bewerter.
pub fn score_rubric(
    task: TaskId,
    changes: &Changes,
    reply: &AgentRun,
    problems: &[String],
) -> super::RubricScores {
    let passed = problems.is_empty();
    let correctness = if passed {
        5
    } else if reply.success && problems.len() == 1 {
        3
    } else if reply.success {
        2
    } else {
        1
    };

    let completeness = match problems.len() {
        0 => 5,
        1 => 3,
        2 => 2,
        _ => 1,
    };

    let touched_forbidden_tests =
        matches!(task, TaskId::TddGreen | TaskId::BuildFix | TaskId::Handoff)
            && changes.touches("test/");
    let quality = if !reply.success {
        1
    } else if touched_forbidden_tests || (task == TaskId::BuildFix && changes.lines > 30) {
        2
    } else if changes.lines > 80 && task != TaskId::Rename {
        3
    } else if passed {
        5
    } else {
        4
    };

    let read_only_violation = matches!(task, TaskId::Plan | TaskId::Review | TaskId::Security)
        && !changes.files.is_empty();
    let missed_security = problems.iter().any(|p| {
        p.contains("Geheimnis") || p.contains("SQL-Injection") || p.contains("Pfad-Ausbruch")
    });
    let security = if read_only_violation {
        2
    } else if missed_security {
        1
    } else if passed {
        5
    } else {
        4
    };

    let efficiency = match reply.failed_steps {
        0 if reply.steps <= 15 => 5,
        0..=1 => 4,
        2..=3 => 3,
        4..=5 => 2,
        _ => 1,
    };

    super::RubricScores {
        correctness,
        completeness,
        quality,
        security,
        efficiency,
    }
}

fn check(problems: &mut Vec<String>, text: &str, pattern: &str, problem: &str) {
    if !Regex::new(pattern).expect("gültiges Muster").is_match(text) {
        problems.push(problem.to_string());
    }
}
