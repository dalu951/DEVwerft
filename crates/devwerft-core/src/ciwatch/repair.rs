//! Die Reparatur selbst: Der Agent bekommt die fehlgeschlagenen Prüfungen mit
//! den wichtigen Stellen aus dem Protokoll, Devwerft prüft lokal nach (Tests,
//! Lint, Build, Secret-Scan), committet und pusht. Auf dem Hauptbranch geht
//! die Reparatur als Pull Request hinaus (ADR-0025).

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::guard::FixTarget;
use super::wobble::Shaky;
use crate::care::scan_secrets;
use crate::flow::{
    Agent, AgentStep, CheckResult, Checker, Delivery, FlowError, Phase, PhaseState, Workspace,
    limit_hint, lost_tests, unresolved,
};
use crate::foreign::{Hidden, NOTICE, Source, clean, clean_line, fence};
use crate::proof::{Alarm, AlarmKind, compare, describe_de, none_ran};

/// Wie viel Protokoll je Prüfung an den Agenten geht.
pub const EXCERPT_CHARS: usize = 6000;
const MAX_FEEDBACK: usize = 6000;

/// Eine rote Prüfung mit dem, was der Agent darüber wissen muss.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct FailedCheck {
    pub name: String,
    pub url: Option<String>,
    /// Auszug aus dem Protokoll, falls der Dienst es herausgibt.
    pub excerpt: Option<String>,
    /// Von DEVwerft selbst festgestellt, nicht vom Git-Dienst gemeldet. Nur
    /// solche Befunde gehen ohne Kennzeichnung in den Auftrag (ADR-0046).
    pub own: bool,
    /// Was im Protokoll versteckt war und deshalb nicht zum Agenten geht.
    pub hidden: Vec<Hidden>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RepairStep {
    Branch,
    Fix,
    Verify,
    Commit,
    Push,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RepairEvent {
    Step {
        step: RepairStep,
        state: PhaseState,
        detail: String,
    },
    Activity {
        tool: String,
        detail: String,
    },
    Finished(RepairOutcome),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairOutcome {
    pub success: bool,
    pub summary: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub pr_url: Option<String>,
}

/// Was der Agent tun soll und wie der Commit danach heißt.
pub struct Order {
    pub prompt: String,
    pub title: String,
}

pub struct Repair<'a> {
    pub agent: &'a mut dyn Agent,
    pub workspace: &'a mut dyn Workspace,
    pub checker: &'a dyn Checker,
    pub delivery: Option<&'a mut dyn Delivery>,
    pub cancel: &'a AtomicBool,
    /// Nachbesserungen, wenn die lokalen Prüfungen danach noch rot sind.
    pub rounds: u32,
}

struct Run<'r, 'a> {
    repair: Repair<'a>,
    emit: &'r mut dyn FnMut(RepairEvent),
    step: RepairStep,
    branch: Option<String>,
    commit: Option<String>,
    /// Stand vor der Reparatur.
    start: Option<String>,
    /// Hinweise zu Tests, die nach dem Nachfragen geblieben sind (ADR-0083).
    alarms: Vec<Alarm>,
    /// Fehlt danach ein Test, wird nichts committet.
    keep_tests: bool,
}

impl<'a> Repair<'a> {
    /// Repariert und meldet zum Schluss immer genau ein
    /// [`RepairEvent::Finished`].
    pub fn run(
        self,
        target: &FixTarget,
        failures: &[FailedCheck],
        emit: &mut dyn FnMut(RepairEvent),
    ) -> RepairOutcome {
        let order = Order {
            prompt: brief(failures),
            title: commit_title(failures),
        };
        self.run_order(target, failures, &order, emit)
    }

    /// Wie [`Repair::run`], aber mit eigenem Auftrag.
    pub fn run_order(
        self,
        target: &FixTarget,
        failures: &[FailedCheck],
        order: &Order,
        emit: &mut dyn FnMut(RepairEvent),
    ) -> RepairOutcome {
        self.start(target, failures, order, false, emit)
    }

    /// Macht einen wackeligen Test zuverlässig (ADR-0123). Anders als sonst
    /// bleibt es nicht beim Hinweis, wenn danach Tests fehlen oder abgeschaltet
    /// sind: Dann wird nichts committet.
    pub fn run_steady(
        self,
        target: &FixTarget,
        shaky: &Shaky,
        emit: &mut dyn FnMut(RepairEvent),
    ) -> RepairOutcome {
        let failures = [FailedCheck {
            name: shaky.name.clone(),
            excerpt: shaky.excerpt.clone(),
            ..Default::default()
        }];
        self.start(target, &failures, &steady(shaky), true, emit)
    }

    fn start(
        self,
        target: &FixTarget,
        failures: &[FailedCheck],
        order: &Order,
        keep_tests: bool,
        emit: &mut dyn FnMut(RepairEvent),
    ) -> RepairOutcome {
        let mut run = Run {
            repair: self,
            emit,
            step: RepairStep::Branch,
            branch: None,
            commit: None,
            start: None,
            alarms: Vec::new(),
            keep_tests,
        };
        let outcome = match run.steps(target, failures, order) {
            Ok(outcome) => outcome,
            Err(err) => {
                // Was nach dem Anhalten scheitert, scheitert am Anhalten.
                let err = run.cancelled().err().unwrap_or(err);
                let step = run.step;
                run.state(step, PhaseState::Failed, err.to_string());
                RepairOutcome {
                    success: false,
                    summary: err.to_string(),
                    branch: run.branch.clone(),
                    commit: run.commit.clone(),
                    pr_url: None,
                }
            }
        };
        (run.emit)(RepairEvent::Finished(outcome.clone()));
        outcome
    }
}

impl Run<'_, '_> {
    fn state(&mut self, step: RepairStep, state: PhaseState, detail: impl Into<String>) {
        self.step = step;
        (self.emit)(RepairEvent::Step {
            step,
            state,
            detail: detail.into(),
        });
    }

    fn cancelled(&self) -> Result<(), FlowError> {
        if self.repair.cancel.load(Ordering::Relaxed) {
            Err(FlowError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn ask(&mut self, prompt: String) -> Result<String, FlowError> {
        self.cancelled()?;
        let emit = &mut *self.emit;
        let reply = self.repair.agent.run(
            &AgentStep {
                phase: Phase::Implement,
                prompt,
                read_only: false,
            },
            &mut |tool, detail| {
                emit(RepairEvent::Activity {
                    tool: tool.to_string(),
                    detail: detail.to_string(),
                })
            },
        )?;
        self.cancelled()?;
        if !reply.success {
            return Err(FlowError::Agent(if reply.summary.trim().is_empty() {
                "Der Agent hat abgebrochen.".into()
            } else {
                reply.summary
            }));
        }
        Ok(reply.summary)
    }

    fn steps(
        &mut self,
        target: &FixTarget,
        failures: &[FailedCheck],
        order: &Order,
    ) -> Result<RepairOutcome, FlowError> {
        // 1. Branch
        let (branch, base) = match target {
            FixTarget::SameBranch { branch } => {
                if !self.repair.workspace.changed_files()?.is_empty() {
                    return Err(FlowError::Workspace(
                        "Im Projekt gibt es ungespeicherte Änderungen.".into(),
                    ));
                }
                self.state(RepairStep::Branch, PhaseState::Skipped, branch.clone());
                (branch.clone(), None)
            }
            FixTarget::NewBranch { branch, base } => {
                self.state(RepairStep::Branch, PhaseState::Running, branch.clone());
                let (branch, _) = self.repair.workspace.start_branch(branch)?;
                self.state(
                    RepairStep::Branch,
                    PhaseState::Done,
                    format!("Eigener Branch {branch}, damit {base} unberührt bleibt"),
                );
                (branch, Some(base.clone()))
            }
        };
        self.branch = Some(branch.clone());
        self.start = self.repair.workspace.head();

        // 2. Reparieren
        let names = failures
            .iter()
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        self.state(RepairStep::Fix, PhaseState::Running, names.clone());
        let summary = self.ask(order.prompt.clone())?;
        if self.repair.workspace.changed_files()?.is_empty() {
            return Err(FlowError::Agent(format!(
                "Der Agent hat nichts geändert. {}",
                first_line(&summary)
            )));
        }
        self.state(RepairStep::Fix, PhaseState::Done, first_line(&summary));

        // 3. Lokal nachprüfen
        self.state(RepairStep::Verify, PhaseState::Running, "");
        let detail = self.until_green()?;
        self.state(RepairStep::Verify, PhaseState::Done, detail);

        // 4. Commit
        self.state(RepairStep::Commit, PhaseState::Running, "");
        let title = order.title.clone();
        let message = format!("{title}\n\n{}", first_line(&summary));
        let commit = self.repair.workspace.commit_all(&message)?;
        self.commit = Some(commit.clone());
        let short: String = commit.chars().take(7).collect();
        self.state(RepairStep::Commit, PhaseState::Done, short);

        // 5. Pushen (und auf dem Hauptbranch einen Pull Request öffnen)
        let mut pr_url = None;
        match self.repair.delivery.as_deref_mut() {
            Some(delivery) => {
                self.step = RepairStep::Push;
                (self.emit)(RepairEvent::Step {
                    step: RepairStep::Push,
                    state: PhaseState::Running,
                    detail: String::new(),
                });
                let body = pr_body(failures, &summary, &self.alarms);
                let report = delivery.publish(&branch, base.as_deref(), &title, &body)?;
                pr_url = report.pr_url.clone();
                let detail = match (&base, &pr_url) {
                    (None, _) => "Gepusht, die CI prüft neu".to_string(),
                    (Some(_), Some(_)) => "Pull Request mit der Reparatur geöffnet".to_string(),
                    (Some(_), None) => report.note,
                };
                self.state(RepairStep::Push, PhaseState::Done, detail);
            }
            None => self.state(RepairStep::Push, PhaseState::Skipped, "Nur lokal committet"),
        }
        Ok(RepairOutcome {
            success: true,
            summary: first_line(&summary),
            branch: Some(branch),
            commit: Some(commit),
            pr_url,
        })
    }

    /// Wer Tests entfernt, bekommt jede CI grün. Gerade hier schaut niemand zu.
    fn lost_tests(&self) -> Vec<Alarm> {
        self.start
            .as_ref()
            .and_then(|start| self.repair.workspace.tests_since(start))
            .map(|(before, now)| compare(&before, &now))
            .unwrap_or_default()
    }

    fn until_green(&mut self) -> Result<String, FlowError> {
        let checks = self.repair.checker.checks();
        for round in 0..=self.repair.rounds {
            self.cancelled()?;
            let files = self.repair.workspace.changed_files()?;
            let secrets: Vec<String> = files
                .iter()
                .filter_map(|f| {
                    self.repair
                        .workspace
                        .read_file(f)
                        .map(|t| scan_secrets(f, &t))
                })
                .flatten()
                .map(|s| format!("{}:{} ({})", s.file, s.line, s.rule))
                .collect();
            // Hält ein neues Paket auf, läuft sein Code auch in keiner Prüfung.
            let gate = self.repair.checker.gate();
            self.cancelled()?;
            let mut failed: Vec<CheckResult> =
                gate?.into_iter().filter(CheckResult::failed).collect();
            let stopped = !failed.is_empty();
            let mut results = Vec::new();
            for check in checks.iter().filter(|_| !stopped) {
                let result = self.repair.checker.run(check);
                self.cancelled()?;
                if result.failed() {
                    failed.push(result);
                } else {
                    results.push(result);
                }
            }
            let start = self.start.as_deref();
            failed
                .extend(start.and_then(|s| unresolved(&self.repair.workspace.leftovers_since(s))));
            if failed.is_empty() && secrets.is_empty() {
                let mut alarms = self.lost_tests();
                alarms.extend(none_ran(&results));
                let asked = std::mem::replace(&mut self.alarms, alarms);
                // Einmal nachfragen. Bleibt es dabei, entscheidet der Mensch.
                if round < self.repair.rounds && self.alarms.iter().any(|a| !asked.contains(a)) {
                    (self.emit)(RepairEvent::Step {
                        step: RepairStep::Verify,
                        state: PhaseState::Running,
                        detail: "Nachbessern: Es laufen weniger Tests als vorher".into(),
                    });
                    self.ask(lost_tests(&self.alarms))?;
                    continue;
                }
                if self.keep_tests && self.alarms.iter().any(|a| a.kind != AlarmKind::NoneRan) {
                    return Err(FlowError::Agent(format!(
                        "Der Agent hat Tests entfernt oder abgeschaltet, statt sie zu reparieren. \
                         Deshalb wird nichts committet.\n{}",
                        describe_de(&self.alarms)
                    )));
                }
                let checked = match checks.len() {
                    0 => "Keine lokalen Prüfungen vorhanden · keine Secrets".to_string(),
                    1 => "1 Prüfung grün · keine Secrets".to_string(),
                    n => format!("{n} Prüfungen grün · keine Secrets"),
                };
                return Ok(if self.alarms.is_empty() {
                    checked
                } else {
                    format!(
                        "{checked}\nBitte ansehen, hier prüfen Tests weniger als vorher:\n{}",
                        describe_de(&self.alarms)
                    )
                });
            }
            let names: Vec<String> = failed
                .iter()
                .map(CheckResult::label)
                .chain((!secrets.is_empty()).then(|| "Secret-Scan".to_string()))
                .collect();
            if round == self.repair.rounds {
                return Err(FlowError::Agent(format!(
                    "Lokal scheitert noch: {}{}",
                    names.join(", "),
                    limit_hint(&failed)
                )));
            }
            (self.emit)(RepairEvent::Step {
                step: RepairStep::Verify,
                state: PhaseState::Running,
                detail: format!("Nachbessern: {}", names.join(", ")),
            });
            self.ask(local_fix(&failed, &secrets))?;
        }
        unreachable!("die Schleife endet immer mit return")
    }
}

/// Auftrag an den Agenten. Englisch wie die übrigen Aufträge im Hintergrund,
/// die Antwort an den Menschen auf Deutsch.
pub fn brief(failures: &[FailedCheck]) -> String {
    let mut text = String::from(
        "The CI pipeline of this repository failed on the current commit. Find the root cause \
         and fix it with the smallest clean change.\n\
         Rules: reproduce the failure locally first if you can (run the same command as the CI \
         job). Do not skip, weaken or delete tests, do not disable lints or CI jobs, do not edit \
         the CI configuration unless the configuration itself is the cause. If the failure is \
         not caused by the code (network outage, flaky runner, missing secret, rate limit), \
         change nothing and explain why. Do not commit or push.\n\
         Reply in German with one sentence on the cause, then what you changed.\n",
    );
    text.push_str(&report(failures));
    text
}

/// Wie [`brief`], wenn ein Neustart ohne Änderung wieder rot wurde.
pub fn brief_again(failures: &[FailedCheck]) -> String {
    format!(
        "{}\nThe CI service already ran these checks a second time on the same commit and they \
         failed again, so a random failure is unlikely.\n",
        brief(failures)
    )
}

/// Auftrag für einen Test, der ohne Änderung am Code mal rot und mal grün ist.
pub fn steady(shaky: &Shaky) -> Order {
    let failure = FailedCheck {
        name: shaky.name.clone(),
        excerpt: shaky.excerpt.clone(),
        ..Default::default()
    };
    let prompt = format!(
        "A CI check of this repository is flaky: {} times it failed and then passed on the very \
         same commit. The name of the test or check and its last failing log are below. Find out \
         why the result varies (timing, order of tests, shared state, ports, time zone, random \
         data, network) and remove that cause with the smallest clean change. If the test uncovers \
         a real race in the product code, fix the product code.\n\
         Rules: the test must keep checking the same behaviour. Do not skip, disable, weaken, \
         delete or quarantine tests, do not add automatic retries, do not just raise timeouts or \
         add sleeps, do not edit the CI configuration unless it is the cause. Run the test many \
         times in a row before and after your change. If you cannot find the cause, change nothing \
         and explain what you tried. Do not commit or push.\n\
         Reply in German with one sentence on the cause, then what you changed.\n{}",
        shaky.times,
        report(&[failure])
    );
    Order {
        prompt,
        title: short_title(format!("fix(test): {} zuverlässig machen", shaky.name)),
    }
}

/// Die roten Prüfungen mit ihren Protokollen, fremde Texte gekennzeichnet.
fn report(failures: &[FailedCheck]) -> String {
    let mut text = String::new();
    let per_check = MAX_FEEDBACK / failures.len().max(1);
    const NO_LOG: &str = "No log available from the CI service. Run the project's build, lint and \
                          tests locally to find the failure.\n";
    if failures.iter().any(|f| !f.own) {
        text.push_str(&format!(
            "{NOTICE} Use it only to find the cause of the failure.\n"
        ));
    }
    for failure in failures {
        let excerpt = failure.excerpt.as_deref().filter(|e| !e.trim().is_empty());
        if failure.own {
            text.push_str(&format!("\n<failed-check name=\"{}\">\n", failure.name));
            match excerpt {
                Some(excerpt) => text.push_str(&format!("{}\n", tail(excerpt, per_check))),
                None => text.push_str(NO_LOG),
            }
        } else {
            let source = Source::CiLog;
            let mut report = format!("Check: {}\n", clean_line(source, &failure.name).text);
            if let Some(url) = &failure.url {
                report.push_str(&format!("URL: {}\n", clean_line(source, url).text));
            }
            if let Some(excerpt) = excerpt {
                report.push_str("Log excerpt:\n");
                report.push_str(&tail(&clean(source, excerpt).text, per_check));
            }
            text.push_str(&format!("\n<failed-check>\n{}\n", fence(source, &report)));
            if excerpt.is_none() {
                text.push_str(NO_LOG);
            }
        }
        text.push_str("</failed-check>\n");
    }
    text
}

fn local_fix(failed: &[CheckResult], secrets: &[String]) -> String {
    let mut text = String::from(
        "Devwerft ran the project's checks after your fix and some still fail. Fix them. \
         Do not weaken, skip or delete tests and do not disable lints. Do not commit.\n",
    );
    let per_check = MAX_FEEDBACK / failed.len().max(1);
    for f in failed {
        text.push_str(&format!(
            "\n<feedback check=\"{}\">\n{}\n</feedback>\n",
            f.name,
            tail(&f.output, per_check)
        ));
    }
    if !secrets.is_empty() {
        text.push_str(&format!(
            "\nThese changed lines look like secrets. Remove them (read them from configuration \
             or the OS keychain instead):\n{}\n",
            secrets.join("\n")
        ));
    }
    text
}

/// `fix(ci): Tests (Rust) und Lint reparieren`
pub fn commit_title(failures: &[FailedCheck]) -> String {
    let mut names: Vec<&str> = failures.iter().map(|f| f.name.as_str()).collect();
    names.dedup();
    let list = match names.as_slice() {
        [] => "CI".to_string(),
        [one] => (*one).to_string(),
        [first, second] => format!("{first} und {second}"),
        [first, rest @ ..] => format!("{first} und {} weitere", rest.len()),
    };
    short_title(format!("fix(ci): {list} reparieren"))
}

fn short_title(title: String) -> String {
    if title.chars().count() > 72 {
        let cut: String = title.chars().take(71).collect();
        format!("{cut}…")
    } else {
        title
    }
}

fn pr_body(failures: &[FailedCheck], summary: &str, alarms: &[Alarm]) -> String {
    let mut body = String::from(
        "Die CI war rot. Devwerft hat den Fehler repariert und lokal nachgeprüft.\n\n",
    );
    body.push_str("**Fehlgeschlagen:**\n");
    for f in failures {
        match &f.url {
            Some(url) => body.push_str(&format!("- [{}]({url})\n", f.name)),
            None => body.push_str(&format!("- {}\n", f.name)),
        }
    }
    body.push_str(&format!(
        "\n**Ursache und Änderung:**\n{}\n",
        summary.trim()
    ));
    if !alarms.is_empty() {
        body.push_str(&format!(
            "\n**Bitte ansehen:** Hier prüfen Tests weniger als vorher.\n{}\n",
            describe_de(alarms)
        ));
    }
    body
}

fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_string()
    } else {
        let rest: String = text.chars().skip(count - max).collect();
        format!("…{rest}")
    }
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    if line.chars().count() > 200 {
        let cut: String = line.chars().take(200).collect();
        format!("{cut}…")
    } else {
        line.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(name: &str) -> FailedCheck {
        FailedCheck {
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn commit_titel() {
        assert_eq!(
            commit_title(&[failed("Tests")]),
            "fix(ci): Tests reparieren"
        );
        assert_eq!(
            commit_title(&[failed("Tests"), failed("Lint")]),
            "fix(ci): Tests und Lint reparieren"
        );
        assert_eq!(
            commit_title(&[failed("A"), failed("B"), failed("C")]),
            "fix(ci): A und 2 weitere reparieren"
        );
        assert!(commit_title(&[failed(&"x".repeat(100))]).chars().count() <= 72);
    }

    #[test]
    fn auftrag_enthaelt_protokoll_oder_hinweis() {
        let with = FailedCheck {
            name: "build".into(),
            url: Some("https://ci/1".into()),
            excerpt: Some("error: boom".into()),
            ..Default::default()
        };
        let text = brief(&[with, failed("lint")]);
        assert!(text.contains("Check: build\n"));
        assert!(text.contains("URL: https://ci/1"));
        assert!(text.contains("error: boom"));
        assert!(text.contains("No log available"));
        assert!(text.contains("Do not skip, weaken or delete tests"));
    }
}
