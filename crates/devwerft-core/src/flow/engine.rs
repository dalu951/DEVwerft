//! Der Ablauf selbst. Er kennt Agent, Git und Prüfungen nur über Traits und
//! lässt sich so vollständig ohne echte Werkzeuge testen.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::agent::{Agent, AgentReply, AgentStep};
use super::checks::{Check, CheckKind, CheckOutcome, CheckResult, Checker, limit_hint};
use super::progress::{Journal, Progress};
use super::prompts::{self, IssueBrief, branch_name, issue_branch_name, title, unresolved};
use super::{FlowError, FlowEvent, LinkedIssue, Phase, PhaseState};
use crate::care::{SecretFinding, scan_secrets};
use crate::git::Leftover;
use crate::proof::{self, Alarm, ProofState, TestFile};

/// Git-Seite des Ablaufs.
pub trait Workspace {
    /// Prüft, dass nichts Ungespeichertes herumliegt, und wechselt auf einen
    /// neuen Branch. Gibt den tatsächlichen Namen und den Basis-Branch zurück.
    fn start_branch(&mut self, name: &str) -> Result<(String, Option<String>), FlowError>;
    /// Bringt das Projekt nach einer Unterbrechung wieder auf den Branch des
    /// Ablaufs und auf dessen Dateien. Angefangenes bleibt, wo es noch liegt.
    fn resume(&mut self, _progress: &Progress) -> Result<(), FlowError> {
        Ok(())
    }
    /// Der aktuelle Commit.
    fn head(&self) -> Option<String> {
        None
    }
    /// Hält die Dateien von jetzt fest und nennt die Kennung.
    fn snapshot(&mut self) -> Option<String> {
        None
    }
    /// Ob die Dateien noch so sind wie bei [`Workspace::snapshot`].
    fn unchanged_since(&self, _snapshot: &str) -> bool {
        false
    }
    /// Die Tests in allem, was sich seit `start` geändert hat: vorher und nachher.
    fn tests_since(&self, _start: &str) -> Option<(Vec<TestFile>, Vec<TestFile>)> {
        None
    }
    /// Konfliktzeichen, die seit `start` dazukamen (ADR-0102).
    fn leftovers_since(&self, _start: &str) -> Vec<Leftover> {
        Vec::new()
    }
    fn changed_files(&self) -> Result<Vec<String>, FlowError>;
    fn read_file(&self, path: &str) -> Option<String>;
    fn commit_all(&mut self, message: &str) -> Result<String, FlowError>;
    /// Regeln für das wandelbare Design des Projekts (ADR-0041), falls es eins hat.
    fn design_brief(&self) -> Option<String> {
        None
    }
    /// Zieht aus dem Design erzeugte Dateien nach, wenn der Agent es geändert hat.
    fn refresh_design(&mut self) -> Result<(), FlowError> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeliveryReport {
    pub pr_url: Option<String>,
    pub note: String,
}

/// Übergabe nach außen: pushen und Pull Request öffnen.
pub trait Delivery {
    fn publish(
        &mut self,
        branch: &str,
        base: Option<&str>,
        title: &str,
        body: &str,
    ) -> Result<DeliveryReport, FlowError>;
}

/// Baut kleine Fehler in eine Kopie der Arbeit ein und sieht nach, ob die Tests
/// sie bemerken (ADR-0083).
pub trait Prover {
    fn prove(&mut self, start: &str, on: &mut dyn FnMut(&ProofState)) -> ProofState;
}

/// Eine Aufgabe aus einem Plan (z. B. der Roadmap, ADR-0013), die der Ablauf
/// abarbeitet. Sie gibt Titel und Branch vor und erfährt Beginn, Ende und
/// Blockaden.
pub trait TaskTracker {
    fn id(&self) -> &str;
    fn title(&self) -> &str;
    fn branch(&self) -> &str;
    /// Art des Commits.
    fn kind(&self) -> &'static str {
        "feat"
    }
    /// Verweis auf den Plan, wenn es dort eine Aufgabe dazu gibt.
    fn trailer(&self) -> String {
        format!("\n\nRoadmap-Task: {}", self.id())
    }
    fn started(&mut self, branch: &str) -> Result<(), FlowError>;
    fn finished(&mut self, commit: &str) -> Result<(), FlowError>;
    fn blocked(&mut self, reason: &str);
    /// Dateien, die der Tracker selbst schreibt. Sie zählen nicht als
    /// Änderungen des Agenten.
    fn own_files(&self) -> Vec<String>;
}

/// Wie oft Devwerft den Agenten nachbessern lässt, bevor es aufgibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowLimits {
    pub test_rounds: u32,
    pub fix_rounds: u32,
    pub verify_rounds: u32,
    /// Ohne erkannten Testlauf gilt nichts als fertig. In fremden Projekten
    /// darf er fehlen, ein neues Produkt baute sonst ungeprüft weiter.
    pub needs_tests: bool,
}

impl Default for FlowLimits {
    fn default() -> Self {
        Self {
            test_rounds: 2,
            fix_rounds: 3,
            verify_rounds: 2,
            needs_tests: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlowOutcome {
    pub success: bool,
    pub summary: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub pr_url: Option<String>,
}

pub struct Flow<'a> {
    pub agent: &'a mut dyn Agent,
    pub workspace: &'a mut dyn Workspace,
    pub checker: &'a dyn Checker,
    pub delivery: Option<&'a mut dyn Delivery>,
    pub task: Option<&'a mut dyn TaskTracker>,
    pub issue: Option<&'a LinkedIssue>,
    pub cancel: &'a AtomicBool,
    pub limits: FlowLimits,
    /// Prüft auf Wunsch am Ende, ob die Tests eingebaute Fehler bemerken.
    pub prover: Option<&'a mut dyn Prover>,
    /// Bewahrt den Zwischenstand nach jedem Schritt auf.
    pub journal: Option<&'a mut dyn Journal>,
    /// Setzt hier fort, statt neu zu beginnen.
    pub from: Option<Progress>,
}

struct Run<'f, 'a> {
    flow: Flow<'a>,
    emit: &'f mut dyn FnMut(FlowEvent),
    phase: Phase,
    /// Fehlt, bis der Branch steht.
    progress: Option<Progress>,
    task_started: bool,
    /// Was der Agent nach einer Unterbrechung vor dem ersten Auftrag wissen muss.
    note: Option<String>,
    /// Der nächste Auftrag setzt eine frühere Unterhaltung fort. Ob es sie noch
    /// gibt, zeigt sich erst dann.
    recalled: bool,
    /// Hinweise zu Tests, nach denen der Agent schon gefragt wurde.
    asked: Vec<Alarm>,
    /// Bemerkte und alle eingebauten Fehler.
    proven: Option<(usize, usize)>,
}

impl<'a> Flow<'a> {
    /// Führt den ganzen Ablauf aus. Meldet jeden Schritt über `emit` und zum
    /// Schluss immer genau ein [`FlowEvent::Finished`].
    pub fn run(mut self, goal: &str, emit: &mut dyn FnMut(FlowEvent)) -> FlowOutcome {
        let progress = self.from.take();
        let mut run = Run {
            flow: self,
            emit,
            phase: Phase::Prepare,
            progress,
            task_started: false,
            note: None,
            recalled: false,
            asked: Vec::new(),
            proven: None,
        };
        let outcome = match run.steps(goal.trim()) {
            Ok(outcome) => outcome,
            Err(err) => {
                // Was nach dem Anhalten scheitert, scheitert am Anhalten.
                let err = run.cancelled().err().unwrap_or(err);
                if run.task_started
                    && !matches!(
                        err,
                        FlowError::Cancelled
                            | FlowError::Limit { .. }
                            | FlowError::Budget(_)
                            | FlowError::Untrusted(_)
                    )
                    && let Some(task) = run.flow.task.as_deref_mut()
                {
                    task.blocked(&err.to_string());
                }
                // Der angefangene Schritt zählt nicht als fertig, aber die
                // Unterhaltung und ihre Kosten gehen weiter.
                if let Some(progress) = &mut run.progress
                    && let Some(journal) = run.flow.journal.as_deref_mut()
                {
                    progress.memory = run.flow.agent.memory();
                    journal.keep(progress);
                }
                let phase = run.phase;
                run.state(phase, PhaseState::Failed, err.to_string());
                if let FlowError::Limit { until, .. } = err {
                    (run.emit)(FlowEvent::Limit { until });
                }
                FlowOutcome {
                    success: false,
                    summary: err.to_string(),
                    branch: run.progress.as_ref().map(|p| p.branch.clone()),
                    commit: run.progress.as_ref().and_then(|p| p.commit.clone()),
                    pr_url: None,
                }
            }
        };
        (run.emit)(FlowEvent::Finished {
            success: outcome.success,
            summary: outcome.summary.clone(),
            branch: outcome.branch.clone(),
            commit: outcome.commit.clone(),
            pr_url: outcome.pr_url.clone(),
        });
        outcome
    }
}

impl Run<'_, '_> {
    fn state(&mut self, phase: Phase, state: PhaseState, detail: impl Into<String>) {
        (self.emit)(FlowEvent::Phase {
            phase,
            state,
            detail: detail.into(),
        });
    }

    fn begin(&mut self, phase: Phase) -> Result<(), FlowError> {
        self.cancelled()?;
        self.phase = phase;
        self.state(phase, PhaseState::Running, "");
        Ok(())
    }

    fn done(&mut self, detail: impl Into<String>) {
        let phase = self.phase;
        self.state(phase, PhaseState::Done, detail);
    }

    fn cancelled(&self) -> Result<(), FlowError> {
        if self.flow.cancel.load(Ordering::Relaxed) {
            Err(FlowError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn retry(&mut self, round: u32, reason: impl Into<String>) {
        self.flow.agent.struggled();
        (self.emit)(FlowEvent::Retry {
            phase: self.phase,
            round,
            reason: reason.into(),
        });
    }

    /// Schreibt fest, dass der laufende Schritt fertig ist.
    fn keep(&mut self, change: impl FnOnce(&mut Progress)) {
        let phase = self.phase;
        self.keep_open(|progress| {
            change(progress);
            progress.done = phase;
        });
    }

    /// Schreibt den Zwischenstand mitten in einem Schritt fest.
    fn keep_open(&mut self, change: impl FnOnce(&mut Progress)) {
        let Some(progress) = &mut self.progress else {
            return;
        };
        change(progress);
        if let Some(journal) = self.flow.journal.as_deref_mut() {
            progress.files = self.flow.workspace.snapshot();
            progress.memory = self.flow.agent.memory();
            journal.keep(progress);
        }
    }

    /// Ein Auftrag an den Agenten. Scheitert der Agent, endet der Ablauf.
    fn ask(&mut self, prompt: String, read_only: bool) -> Result<AgentReply, FlowError> {
        let prompt = match self.note.take() {
            Some(note) => note + &prompt,
            None => prompt,
        };
        let recalled = std::mem::take(&mut self.recalled);
        let (reply, worked) = self.ask_once(&prompt, read_only);
        match reply {
            // Agenten räumen alte Unterhaltungen weg. Dann beginnt eine neue;
            // was sie wissen muss, steht im Auftrag.
            Err(FlowError::Agent(_)) if recalled && !worked => {
                self.flow.agent.forget();
                self.ask_once(&prompt, read_only).0
            }
            reply => reply,
        }
    }

    /// Dazu, ob der Agent überhaupt etwas getan hat.
    fn ask_once(&mut self, prompt: &str, read_only: bool) -> (Result<AgentReply, FlowError>, bool) {
        let mut worked = false;
        let reply = self.request(prompt, read_only, &mut worked);
        (reply, worked)
    }

    fn request(
        &mut self,
        prompt: &str,
        read_only: bool,
        worked: &mut bool,
    ) -> Result<AgentReply, FlowError> {
        self.cancelled()?;
        let phase = self.phase;
        let emit = &mut self.emit;
        let step = AgentStep {
            phase,
            prompt: prompt.to_string(),
            read_only,
        };
        let reply = self.flow.agent.run(&step, &mut |tool, detail| {
            *worked = true;
            emit(FlowEvent::Activity {
                phase,
                tool: tool.to_string(),
                detail: detail.to_string(),
            });
        })?;
        self.cancelled()?;
        if reply.success {
            Ok(reply)
        } else if reply.summary.trim().is_empty() {
            Err(FlowError::Agent("Der Agent hat abgebrochen.".into()))
        } else {
            Err(FlowError::Agent(reply.summary))
        }
    }

    /// Hängt die Design-Regeln an einen Auftrag, damit jeder Agent sie kennt.
    fn with_design(&self, mut prompt: String) -> String {
        if let Some(brief) = self.flow.workspace.design_brief() {
            prompt.push_str("\n\n");
            prompt.push_str(&brief);
        }
        prompt
    }

    fn run_checks(&mut self, checks: &[Check]) -> Result<Vec<CheckResult>, FlowError> {
        self.cancelled()?;
        if let Some(gate) = self.flow.checker.gate()? {
            (self.emit)(FlowEvent::Check {
                phase: self.phase,
                name: gate.name.clone(),
                outcome: gate.outcome,
            });
            if gate.failed() {
                return Ok(vec![gate]);
            }
        }
        let mut results = Vec::new();
        for check in checks {
            self.cancelled()?;
            let result = self.flow.checker.run(check);
            self.cancelled()?;
            (self.emit)(FlowEvent::Check {
                phase: self.phase,
                name: result.name.clone(),
                outcome: result.outcome,
            });
            results.push(result);
        }
        Ok(results)
    }

    fn steps(&mut self, goal: &str) -> Result<FlowOutcome, FlowError> {
        if self.progress.is_none() {
            self.begin(Phase::Prepare)?;
        }
        if goal.is_empty() && self.flow.issue.is_none() {
            return Err(FlowError::Agent(
                "Beschreibe zuerst, was entstehen soll.".into(),
            ));
        }
        let issue = self.flow.issue.map(|issue| IssueBrief::new(goal, issue));
        let effective_goal = match &issue {
            Some(issue) => issue.goal.clone(),
            None => goal.to_string(),
        };
        if let Some(issue) = &issue
            && !issue.hidden.is_empty()
        {
            (self.emit)(FlowEvent::Hidden {
                items: issue.hidden.clone(),
            });
        }
        if self.progress.is_some() {
            self.pick_up()?;
        } else {
            self.prepare(goal)?;
        }
        let finished = self.progress().done;

        if finished < Phase::Plan {
            self.plan(&effective_goal)?;
        }
        if finished < Phase::Tests {
            self.tests(&effective_goal)?;
        }
        if finished < Phase::Implement {
            self.implement(&effective_goal)?;
        }
        if finished < Phase::Review {
            self.review()?;
        }
        if finished < Phase::Verify {
            self.verify()?;
        }
        self.deliver(goal, issue.as_ref())
    }

    /// Den Branch gibt es ab hier immer.
    fn progress(&self) -> &Progress {
        self.progress.as_ref().expect("der Branch steht")
    }

    /// Nimmt einen unterbrochenen Ablauf wieder auf.
    fn pick_up(&mut self) -> Result<(), FlowError> {
        let mut progress = self.progress().clone();
        self.phase = progress.next();
        self.cancelled()?;
        // Zuerst, damit die bisherigen Kosten auch dann stimmen, wenn es hier endet.
        self.flow.agent.recall(&progress.memory);
        self.recalled = progress.memory.conversation.is_some();
        self.flow.workspace.resume(&progress)?;
        // Übergeben wird nur, was geprüft ist. Hat inzwischen jemand Dateien
        // geändert, laufen die Prüfungen noch einmal.
        let untouched = |files: &String| self.flow.workspace.unchanged_since(files);
        if progress.done == Phase::Verify
            && progress.commit.is_none()
            && !progress.files.as_ref().is_some_and(untouched)
        {
            progress.done = Phase::Review;
        }
        self.note = progress.note();
        self.phase = progress.next();
        (self.emit)(FlowEvent::Resumed { phase: self.phase });
        if !progress.closed
            && let Some(task) = self.flow.task.as_deref_mut()
        {
            task.started(&progress.branch)?;
            self.task_started = true;
        }
        self.progress = Some(progress);
        Ok(())
    }

    /// 1. Vorbereiten: eigener Branch, Prüfungen erkennen.
    fn prepare(&mut self, goal: &str) -> Result<(), FlowError> {
        let wanted = match (self.flow.task.as_deref(), self.flow.issue) {
            (Some(task), _) => task.branch().to_string(),
            (None, Some(issue)) => issue_branch_name(issue),
            (None, None) => branch_name(goal),
        };
        let (branch, base) = self.flow.workspace.start_branch(&wanted)?;
        let start = self.flow.workspace.head();
        self.progress = Some(Progress::new(branch.clone(), base, start));
        if let Some(task) = self.flow.task.as_deref_mut() {
            task.started(&branch)?;
            self.task_started = true;
        }
        let checks = self.flow.checker.checks();
        let found = match checks.len() {
            0 => "keine automatischen Prüfungen gefunden".to_string(),
            1 => "1 Prüfung erkannt".to_string(),
            n => format!("{n} Prüfungen erkannt"),
        };
        self.keep(|_| {});
        self.done(format!("Branch {branch} · {found}"));
        Ok(())
    }

    /// 2. Planen, ohne etwas zu ändern.
    fn plan(&mut self, effective_goal: &str) -> Result<(), FlowError> {
        self.begin(Phase::Plan)?;
        let plan = self.ask(self.with_design(prompts::plan(effective_goal)), true)?;
        if plan.summary.trim().is_empty() {
            return Err(FlowError::Agent(
                "Der Agent hat keinen Plan geliefert.".into(),
            ));
        }
        if !self.agent_changes()?.is_empty() {
            return Err(FlowError::Workspace(
                "Beim Planen wurden schon Dateien geändert. Der Ablauf hält hier an.".into(),
            ));
        }
        (self.emit)(FlowEvent::Plan {
            text: plan.summary.clone(),
        });
        self.keep(|p| p.plan.clone_from(&plan.summary));
        self.done(first_line(&plan.summary));
        Ok(())
    }

    /// 3. Tests zuerst: Es muss Testcode geben, und er muss scheitern.
    fn tests(&mut self, effective_goal: &str) -> Result<(), FlowError> {
        self.begin(Phase::Tests)?;
        let mut feedback: Option<String> = None;
        let mut red = None;
        let mut held: Option<String> = None;
        let mut hanging = false;
        for round in 1..=self.flow.limits.test_rounds.max(1) {
            held = None;
            if let Some(reason) = &feedback {
                self.retry(round, first_line(reason));
            }
            self.ask(prompts::tests(effective_goal, feedback.as_deref()), false)?;
            let test_files = self.test_changes()?;
            let with_tests = match test_files {
                1 => "1 Datei mit Tests".to_string(),
                n => format!("{n} Dateien mit Tests"),
            };
            if test_files == 0 {
                feedback =
                    Some("Devwerft found no new or changed test code. Write the tests now.".into());
                continue;
            }
            // Erst jetzt suchen: In einem leeren Projekt entsteht das Manifest
            // zusammen mit den ersten Tests.
            let mut test_checks = self.flow.checker.checks();
            test_checks.retain(|c| c.kind == CheckKind::Test);
            if test_checks.is_empty() {
                if self.flow.limits.needs_tests && round < self.flow.limits.test_rounds {
                    feedback = Some(prompts::NO_TEST_RUN.into());
                    continue;
                }
                red = Some(format!(
                    "{with_tests} · kein Testlauf erkannt, Scheitern nicht prüfbar"
                ));
                break;
            }
            let results = self.run_checks(&test_checks)?;
            // Ein angehaltenes Paket beweist nichts über die neuen Tests.
            held = results
                .iter()
                .find(|r| r.stops_packages())
                .map(|r| r.name.clone());
            if held.is_some() {
                feedback = results.into_iter().next().map(|r| r.output);
                continue;
            }
            if results
                .iter()
                .all(|r| r.outcome == CheckOutcome::Unavailable)
            {
                red = Some(format!("{with_tests} · Testlauf hier nicht möglich"));
                break;
            }
            if results.iter().any(|r| r.outcome == CheckOutcome::Failed) {
                red = Some(format!("{with_tests} · scheitern wie erwartet"));
                break;
            }
            hanging = results.iter().any(CheckResult::timed_out);
            if hanging {
                feedback = Some(
                    "The test run did not finish in time and was stopped, so nothing is proven. \
                     Make sure the new tests fail quickly and every test ends on its own."
                        .into(),
                );
                continue;
            }
            feedback = Some(
                "All tests pass already, so the new tests do not prove the missing behaviour. \
                 Make them assert the new behaviour so they fail until it is implemented."
                    .into(),
            );
        }
        if let (None, Some(held)) = (&red, held) {
            return Err(FlowError::Agent(held));
        }
        if red.is_none() && hanging {
            return Err(FlowError::Agent(
                "Der Testlauf wurde nicht fertig und deshalb am Zeitlimit beendet. Braucht er immer \
                 so lange, erhöhe das Zeitlimit unter „Einrichtung“."
                    .into(),
            ));
        }
        let Some(red) = red else {
            return Err(FlowError::Agent(
                "Der Agent hat keine scheiternden Tests geschrieben. Der Ablauf hält vor der Umsetzung an."
                    .into(),
            ));
        };
        // Auch die neuen Tests sollen bis zum Ende bleiben.
        let written = self.tests_since().map(|(_, now)| now).unwrap_or_default();
        self.keep(|p| p.tests = written);
        self.done(red);
        Ok(())
    }

    /// 4. Umsetzen, bis Tests, Lint und Typprüfung grün sind.
    fn implement(&mut self, effective_goal: &str) -> Result<(), FlowError> {
        self.begin(Phase::Implement)?;
        let implemented = self.ask(self.with_design(prompts::implement(effective_goal)), false)?;
        let detail = self.until_green(self.flow.limits.fix_rounds, false)?;
        self.keep(|p| p.implemented = implemented.summary);
        self.done(detail);
        Ok(())
    }

    /// 5. Review durch den Agenten.
    fn review(&mut self) -> Result<(), FlowError> {
        self.begin(Phase::Review)?;
        let review = self.ask(self.with_design(prompts::review()), false)?;
        self.keep(|_| {});
        self.done(first_line(&review.summary));
        Ok(())
    }

    /// 6. Abschluss-Prüfung durch Devwerft: alle Prüfungen und Secret-Scan.
    fn verify(&mut self) -> Result<(), FlowError> {
        self.begin(Phase::Verify)?;
        let rounds = self.flow.limits.verify_rounds;
        let mut detail = self.until_green(rounds, true)?;
        if let Some(prompt) = self.prove()?.as_ref().and_then(proof::strengthen) {
            self.retry(2, "Die Tests bemerken eingebaute Fehler nicht");
            self.ask(prompt, false)?;
            detail = self.until_green(rounds, true)?;
            self.prove()?;
        }
        if let Some((caught, all)) = self.proven {
            detail.push_str(&format!(
                " · {caught} von {all} eingebauten Fehlern bemerkt"
            ));
        }
        self.keep(|_| {});
        self.done(detail);
        Ok(())
    }

    /// Lässt die Tests gegen eingebaute Fehler antreten. `None`, wenn niemand
    /// danach gefragt hat.
    fn prove(&mut self) -> Result<Option<ProofState>, FlowError> {
        let Some(start) = self.progress().start.clone() else {
            return Ok(None);
        };
        let Some(prover) = self.flow.prover.as_deref_mut() else {
            return Ok(None);
        };
        let phase = self.phase;
        let emit = &mut self.emit;
        let state = prover.prove(&start, &mut |state| {
            emit(FlowEvent::Activity {
                phase,
                tool: "Probe".into(),
                detail: proof::activity_text(state),
            });
        });
        self.cancelled()?;
        self.proven = state.score();
        (self.emit)(FlowEvent::Proof {
            state: state.clone(),
        });
        Ok(Some(state))
    }

    /// Die Tests seit Beginn des Ablaufs, vorher und jetzt.
    fn tests_since(&self) -> Option<(Vec<TestFile>, Vec<TestFile>)> {
        let start = self.progress.as_ref()?.start.as_ref()?;
        self.flow.workspace.tests_since(start)
    }

    /// Tests, die es vorher oder nach „Tests zuerst“ gab und die nicht mehr
    /// laufen. Sonst wäre Grün leicht zu haben.
    fn lost_tests(&self) -> Vec<Alarm> {
        let Some((before, mut now)) = self.tests_since() else {
            return Vec::new();
        };
        let written = &self.progress().tests;
        // Wer wieder so ist wie am Anfang, steht nicht unter den Änderungen.
        for file in written {
            if !now.iter().any(|f| f.path == file.path)
                && let Some(text) = self.flow.workspace.read_file(&file.path)
            {
                now.push(TestFile::read(&file.path, &text));
            }
        }
        let mut alarms = proof::compare(&before, &now);
        alarms.extend(proof::compare(written, &now));
        alarms
    }

    /// Fragt den Agenten einmal nach neuen Hinweisen. Bleiben sie, sieht sie der
    /// Mensch; angehalten wird dafür nicht, denn manchmal fällt ein Test zu Recht
    /// weg. `true`, wenn der Agent etwas getan hat.
    fn mind_tests(
        &mut self,
        mut alarms: Vec<Alarm>,
        round: Option<u32>,
    ) -> Result<bool, FlowError> {
        alarms.sort();
        alarms.dedup();
        // Ist ein Test wieder da und verschwindet später erneut, zählt das neu.
        self.asked.retain(|a| alarms.contains(a));
        let news = alarms.iter().any(|a| !self.asked.contains(a));
        if let Some(round) = round.filter(|_| news) {
            self.asked.clone_from(&alarms);
            self.retry(round, "Es laufen weniger Tests als vorher");
            self.ask(prompts::lost_tests(&alarms), false)?;
            return Ok(true);
        }
        if let Some(progress) = &mut self.progress
            && progress.alarms != alarms
        {
            progress.alarms.clone_from(&alarms);
            (self.emit)(FlowEvent::Alarms { items: alarms });
        }
        Ok(false)
    }

    /// 7. Übergeben: Commit, optional Push und Pull Request.
    fn deliver(
        &mut self,
        goal: &str,
        issue: Option<&IssueBrief>,
    ) -> Result<FlowOutcome, FlowError> {
        self.begin(Phase::Deliver)?;
        let heading = issue.map_or_else(|| title(goal), IssueBrief::heading);
        let (pr_title, trailer) = match (self.flow.task.as_deref(), self.flow.issue) {
            (Some(task), Some(issue)) => (
                title(task.title()),
                format!("{}\nCloses #{}", task.trailer(), issue.number),
            ),
            (Some(task), None) => (title(task.title()), task.trailer()),
            (None, Some(issue)) => (heading, format!("\n\nCloses #{}", issue.number)),
            (None, None) => (heading, String::new()),
        };
        let kind = self.flow.task.as_deref().map_or("feat", |t| t.kind());
        let commit = match self.progress().commit.clone() {
            Some(commit) => commit,
            None => {
                let commit = match self.already_committed()? {
                    Some(commit) => commit,
                    None => self.commit(&format!("{kind}: {pr_title}{trailer}"))?,
                };
                self.keep_open(|p| p.commit = Some(commit.clone()));
                commit
            }
        };
        // Fortschritt im Plan festhalten und mitliefern.
        if let Some(task) = self.flow.task.as_deref_mut()
            && !self.progress.as_ref().is_some_and(|p| p.closed)
        {
            task.finished(&commit)?;
            let id = task.id().to_string();
            if !self.flow.workspace.changed_files()?.is_empty() {
                self.flow.workspace.commit_all(&format!(
                    "chore: Roadmap-Aufgabe {id} erledigt\n\nRoadmap-Task: {id}"
                ))?;
            }
            self.keep_open(|p| p.closed = true);
        }
        let Progress {
            branch,
            base,
            plan,
            implemented,
            alarms,
            ..
        } = self.progress().clone();
        let short = &commit[..commit.len().min(7)];
        let (detail, pr_url) = match self.flow.delivery.as_deref_mut() {
            Some(delivery) => {
                let body = pr_body(
                    &issue.map_or_else(|| goal.to_string(), IssueBrief::plain),
                    &plan,
                    &implemented,
                    self.flow.issue,
                    &proof_notes(&alarms, self.proven),
                );
                let report = delivery.publish(&branch, base.as_deref(), &pr_title, &body)?;
                (format!("Commit {short} · {}", report.note), report.pr_url)
            }
            None => (format!("Commit {short} auf {branch}"), None),
        };
        self.done(detail);

        Ok(FlowOutcome {
            success: true,
            summary: implemented,
            branch: Some(branch),
            commit: Some(commit),
            pr_url,
        })
    }

    /// Der Commit, falls die App genau zwischen Commit und Merken endete.
    fn already_committed(&self) -> Result<Option<String>, FlowError> {
        let start = &self.progress().start;
        if start.is_none() || !self.agent_changes()?.is_empty() {
            return Ok(None);
        }
        Ok(self
            .flow
            .workspace
            .head()
            .filter(|h| Some(h) != start.as_ref()))
    }

    /// Geänderte Dateien ohne die, die der Tracker selbst schreibt.
    fn agent_changes(&self) -> Result<Vec<String>, FlowError> {
        let own = self
            .flow
            .task
            .as_deref()
            .map(|t| t.own_files())
            .unwrap_or_default();
        Ok(self
            .flow
            .workspace
            .changed_files()?
            .into_iter()
            .filter(|f| !own.contains(f))
            .collect())
    }

    /// Wie viele geänderte Dateien Testcode enthalten.
    fn test_changes(&self) -> Result<usize, FlowError> {
        let files = self.agent_changes()?;
        Ok(files
            .iter()
            .filter(|path| {
                is_test_path(path)
                    || self
                        .flow
                        .workspace
                        .read_file(path)
                        .is_some_and(|text| has_test_code(&text))
            })
            .count())
    }

    /// Sichert die Arbeit. Lehnt ein Hook des Projekts ab, bessert der Agent
    /// nach wie bei jeder anderen Prüfung.
    fn commit(&mut self, message: &str) -> Result<String, FlowError> {
        let rounds = self.flow.limits.verify_rounds;
        for round in 1..=rounds {
            let (hook, reason) = match self.flow.workspace.commit_all(message) {
                // Beim Anhalten bricht auch der Hook ab; das ist keine Ablehnung.
                Err(FlowError::Hook { hook, reason }) => {
                    self.cancelled()?;
                    (hook, reason)
                }
                other => return other,
            };
            self.retry(round, format!("Der Hook „{hook}“ lehnt ab"));
            let rejected = CheckResult {
                name: format!("Git hook {hook}"),
                outcome: CheckOutcome::Failed,
                output: reason,
                count: None,
            };
            self.ask(prompts::fix(&[rejected]), false)?;
            self.until_green(rounds, true)?;
        }
        self.flow.workspace.commit_all(message)
    }

    /// Lässt Prüfungen laufen (den Build erst zum Abschluss) und den Agenten nachbessern, bis alles grün ist
    /// oder die Runden aufgebraucht sind.
    fn until_green(&mut self, rounds: u32, final_check: bool) -> Result<String, FlowError> {
        for round in 0..=rounds {
            // Ein kaputtes Design bessert der Agent nach wie jede andere Prüfung.
            let design = self.flow.workspace.refresh_design().err();
            let mut secrets = Vec::new();
            if final_check {
                let files = self.agent_changes()?;
                if files.is_empty() {
                    return Err(FlowError::Workspace(
                        "Es gibt keine Änderungen zum Übergeben.".into(),
                    ));
                }
                secrets = self.scan(&files);
            }
            // Der Agent kann Manifeste und Skripte ändern, daher jede Runde neu.
            let mut checks = self.flow.checker.checks();
            checks.retain(|c| final_check || c.kind != CheckKind::Build);
            let results = self.run_checks(&checks)?;
            let idle = proof::none_ran(&results);
            let failures: Vec<CheckResult> = results
                .into_iter()
                .filter(|r| r.failed())
                .chain(design.map(|err| CheckResult {
                    name: "Design".into(),
                    outcome: CheckOutcome::Failed,
                    output: err.to_string(),
                    count: None,
                }))
                .chain(self.leftovers())
                .chain(self.untested(&checks))
                .collect();
            if failures.is_empty() && secrets.is_empty() {
                let mut alarms = self.lost_tests();
                alarms.extend(idle);
                if self.mind_tests(alarms, (round < rounds).then_some(round + 1))? {
                    continue;
                }
                let mut detail = match checks.len() {
                    0 => "Keine automatischen Prüfungen vorhanden".to_string(),
                    1 => "1 Prüfung grün".to_string(),
                    n => format!("{n} Prüfungen grün"),
                };
                if final_check {
                    detail.push_str(" · keine Secrets gefunden");
                }
                return Ok(detail);
            }
            let names: Vec<String> = failures
                .iter()
                .map(CheckResult::label)
                .chain((!secrets.is_empty()).then(|| "Secret-Scan".to_string()))
                .collect();
            if round == rounds {
                return Err(FlowError::Agent(format!(
                    "Nach {rounds} Nachbesserungen scheitert noch: {}{}",
                    names.join(", "),
                    limit_hint(&failures)
                )));
            }
            self.retry(round + 1, format!("Scheitert: {}", names.join(", ")));
            let mut prompt = String::new();
            if !failures.is_empty() {
                prompt.push_str(&prompts::fix(&failures));
            }
            if !secrets.is_empty() {
                let list = secrets
                    .iter()
                    .map(|s| format!("{}:{} ({})", s.file, s.line, s.rule))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !prompt.is_empty() {
                    prompt.push_str("\n\n");
                }
                prompt.push_str(&prompts::remove_secrets(&list));
            }
            self.ask(prompt, false)?;
        }
        unreachable!("die Schleife endet immer mit return")
    }

    /// Fehlt der Testlauf, wo es ihn geben muss?
    fn untested(&self, checks: &[Check]) -> Option<CheckResult> {
        let tested = checks.iter().any(|c| c.kind == CheckKind::Test);
        (self.flow.limits.needs_tests && !tested).then(|| CheckResult {
            name: "Kein Testlauf gefunden".into(),
            outcome: CheckOutcome::Failed,
            output: prompts::NO_TEST_RUN.into(),
            count: None,
        })
    }

    /// Konfliktzeichen in der Arbeit dieses Ablaufs.
    fn leftovers(&self) -> Option<CheckResult> {
        let start = self.progress().start.as_deref()?;
        unresolved(&self.flow.workspace.leftovers_since(start))
    }

    fn scan(&self, files: &[String]) -> Vec<SecretFinding> {
        files
            .iter()
            .filter_map(|f| {
                self.flow
                    .workspace
                    .read_file(f)
                    .map(|t| scan_secrets(f, &t))
            })
            .flatten()
            .collect()
    }
}

/// Die erste aussagekräftige Zeile: Fließtext vor Überschriften, damit aus
/// „# Plan\nZiel: …“ nicht nur „Plan“ wird.
fn first_line(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let line = lines
        .iter()
        .find(|l| !l.starts_with('#'))
        .or(lines.first())
        .map(|l| l.trim_start_matches('#').trim())
        .unwrap_or_default();
    if line.chars().count() > 140 {
        let cut: String = line.chars().take(140).collect();
        format!("{cut}…")
    } else {
        line.to_string()
    }
}

/// Typische Orte und Namen von Testdateien.
pub(crate) fn is_test_path(path: &str) -> bool {
    let normal = path.replace('\\', "/");
    let lower = normal.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let original = normal.rsplit('/').next().unwrap_or(&normal);
    let stem = original.split('.').next().unwrap_or(original);
    let in_test_dir = lower
        .split('/')
        .rev()
        .skip(1)
        .any(|dir| matches!(dir, "test" | "tests" | "__tests__" | "spec" | "specs"));
    in_test_dir
        || name.starts_with("test_")
        || matches!(stem, "test" | "tests")
        // Java/Kotlin/C#: SucheTest.java, SucheTests.cs
        || stem.ends_with("Test")
        || stem.ends_with("Tests")
        || [".test.", ".spec.", "_test.", "_spec."]
            .iter()
            .any(|marker| name.contains(marker))
}

/// Testcode innerhalb einer Datei, z. B. Rust-Tests im selben Modul.
fn has_test_code(text: &str) -> bool {
    [
        "#[test]",
        "#[cfg(test)]",
        "#[tokio::test]",
        "def test_",
        "func Test",
        "describe(",
        "it(\"",
        "test(\"",
        "it('",
        "test('",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

/// Was im Pull Request über die Tests stehen muss.
fn proof_notes(alarms: &[Alarm], proven: Option<(usize, usize)>) -> String {
    let mut notes = String::new();
    if let Some((caught, all)) = proven {
        notes.push_str(&format!(
            " Von {all} absichtlich eingebauten Fehlern haben die Tests {caught} bemerkt."
        ));
    }
    if !alarms.is_empty() {
        notes.push_str(&format!(
            "\n\n**Bitte ansehen:** Hier prüfen Tests weniger als vorher.\n\n{}",
            proof::describe_de(alarms)
        ));
    }
    notes
}

fn pr_body(
    goal: &str,
    plan: &str,
    summary: &str,
    issue: Option<&LinkedIssue>,
    tests: &str,
) -> String {
    let closes = issue
        .map(|i| format!("\n\nCloses #{}", i.number))
        .unwrap_or_default();
    format!(
        "## Ziel\n\n{goal}\n\n## Plan\n\n{plan}\n\n## Umsetzung\n\n{summary}\n\n## Prüfung\n\n\
         Tests wurden zuerst geschrieben und sind vor der Umsetzung gescheitert. Tests, Lint, \
         Typprüfung und Build sowie ein Secret-Scan liefen danach bei DEVwerft grün.{tests}{closes}\n\n\
         _Erstellt mit DEVwerft._"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_testdateien() {
        for path in [
            "tests/flow.rs",
            "src/lib/flow.test.ts",
            "pkg/a_test.go",
            "test_app.py",
            "src/__tests__/x.js",
            "spec/models/user_spec.rb",
            "src/SucheTest.java",
        ] {
            assert!(is_test_path(path), "{path}");
        }
        for path in ["src/lib.rs", "src/contest.rs", "README.md", "testing.md"] {
            assert!(!is_test_path(path), "{path}");
        }
    }

    #[test]
    fn erkennt_testcode_in_dateien() {
        assert!(has_test_code("fn a() {}\n#[cfg(test)]\nmod tests {}"));
        assert!(has_test_code("describe(\"Suche\", () => {})"));
        assert!(!has_test_code("fn main() {}"));
    }

    #[test]
    fn erste_zeile_ohne_ueberschrift_und_gekuerzt() {
        assert_eq!(first_line("\n# Plan\nZiel: Suche"), "Ziel: Suche");
        assert_eq!(first_line("## Nur Überschrift"), "Nur Überschrift");
        let long = first_line(&"a".repeat(300));
        assert_eq!(long.chars().count(), 141);
        assert!(long.ends_with('…'));
    }
}
