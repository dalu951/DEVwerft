//! Ein Lauf: Der Agent arbeitet, DEVwerft prüft danach selbst nach.
//!
//! Wer nur liest, arbeitet im Projektordner. Wer ändern darf, bekommt eine
//! eigene Arbeitskopie (ADR-0019), damit nichts den Menschen bei der Arbeit
//! stört. Sie wird nie von selbst zusammengeführt oder übertragen.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use super::brief::follow_up;
use super::{Cause, CheckNote, Outcome};
use crate::care::scan_secrets;
use crate::copies::{Copies, Copy, CopyError, SetupRun, Supplier, Supply, lacks_packages};
use crate::diagnostics;
use crate::flow::{
    Agent, AgentStep, CheckOutcome, CheckResult, Checker, FlowError, Phase, unresolved,
};
use crate::git::{GitError, Repo};
use crate::proof::{Alarm, compare, inventory, losses, none_ran};

/// Mehr Bericht wird nicht aufgehoben.
const REPORT: usize = 20_000;
/// Name der Suche nach Zugangsdaten in der Liste der Prüfungen.
pub const SECRET_SCAN: &str = "Secret-Scan";
/// Name des Hinweises auf entfernte oder abgeschaltete Tests.
pub const FEWER_TESTS: &str = "Weniger Tests als vorher";

const NO_CODE: &str =
    "Hier haben Fremde mitgeschrieben. Deshalb startet DEVwerft keinen Code aus der Arbeitskopie.";
const NO_PACKAGES: &str = "In der Arbeitskopie fehlen die Pakete des Projekts. Stelle unter \
                           „Sitzungen“ im Reiter „Parallel“ ein, was vor dem Start läuft.";
/// Für den Agenten, wenn Prüfungen nicht laufen können.
const WITHOUT: &str = "Note from DEVwerft: some packages of the project are not installed in this \
                       copy, so some checks cannot run. Do not install them yourself and do not \
                       work around it. Say in your report what you could not check.";

/// Fragt den Agenten und liefert seinen Bericht.
fn ask(
    agent: &mut dyn Agent,
    prompt: String,
    read_only: bool,
    cancel: &AtomicBool,
) -> Result<String, FlowError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(FlowError::Cancelled);
    }
    let phase = if read_only {
        Phase::Plan
    } else {
        Phase::Implement
    };
    let step = AgentStep {
        phase,
        prompt,
        read_only,
    };
    let reply = agent.run(&step, &mut |_, _| {})?;
    let report = shortened(reply.summary.trim());
    if reply.success {
        Ok(report)
    } else if report.is_empty() {
        Err(FlowError::Agent("Der Agent hat abgebrochen.".into()))
    } else {
        Err(FlowError::Agent(report))
    }
}

fn shortened(text: &str) -> String {
    if text.chars().count() <= REPORT {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(REPORT).collect();
    cut.push('…');
    cut
}

/// Ein Lauf, der nur liest.
pub fn read(
    agent: &mut dyn Agent,
    prompt: String,
    cancel: &AtomicBool,
) -> Result<Outcome, FlowError> {
    Ok(Outcome {
        report: ask(agent, prompt, true, cancel)?,
        ..Outcome::default()
    })
}

/// Die Arbeitskopie eines Laufs, der ändern darf.
pub struct Desk<'a> {
    copies: &'a Copies,
    repo: &'a Repo,
    name: String,
    pub path: PathBuf,
    /// Was nicht vom Agenten stammt, z. B. aus der Einrichtung.
    before: RefCell<BTreeSet<String>>,
    needs_setup: bool,
    /// Commit, von dem die Kopie ausgeht.
    start: Option<String>,
}

impl<'a> Desk<'a> {
    /// Nach Zeitplan ist die Kopie so ausgestattet, wie es für parallele Agenten
    /// eingestellt ist (ADR-0076). Nach einem Ereignis schreiben Fremde mit:
    /// Dann kommen keine Geheimdateien mit und es läuft keine Einrichtung.
    /// `from` ist der Ausgangs-Branch, sonst der gerade aktive.
    pub fn open(
        copies: &'a Copies,
        repo: &'a Repo,
        title: &str,
        agent: &str,
        cause: Cause,
        from: Option<&str>,
    ) -> Result<Self, CopyError> {
        let equipped = cause == Cause::Schedule;
        let copy = if equipped {
            copies.create(repo, title, agent, from)?.copy
        } else {
            copies.create_bare(repo, title, agent, from)?
        };
        Self::at(copies, repo, copy, equipped)
    }

    /// Eine Kopie vom Stand des Branches `from`, z. B. `origin/suche`, ohne
    /// Geheimdateien und Einrichtung.
    pub fn open_at(
        copies: &'a Copies,
        repo: &'a Repo,
        title: &str,
        agent: &str,
        from: &str,
    ) -> Result<Self, CopyError> {
        let copy = copies.create_bare(repo, title, agent, Some(from))?;
        Self::at(copies, repo, copy, false)
    }

    fn at(
        copies: &'a Copies,
        repo: &'a Repo,
        copy: Copy,
        equipped: bool,
    ) -> Result<Self, CopyError> {
        let start = Repo::open(&copy.worktree.path)?
            .log(1)?
            .into_iter()
            .next()
            .map(|commit| commit.id);
        Ok(Self {
            start,
            copies,
            repo,
            name: copy.worktree.name,
            path: copy.worktree.path,
            before: RefCell::default(),
            needs_setup: equipped && copy.needs_setup,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Commit, von dem die Kopie ausgeht.
    pub fn start(&self) -> Option<&str> {
        self.start.as_deref()
    }

    /// Tests, die der Agent entfernt oder abgeschaltet hat (ADR-0083). Dafür
    /// läuft kein Code, das geht also auch nach einem Ereignis.
    fn lost_tests(&self) -> Vec<Alarm> {
        let Some(start) = &self.start else {
            return Vec::new();
        };
        match Repo::open(&self.path).and_then(|repo| repo.since(start)) {
            Ok(files) => {
                let (before, now) = inventory(&files);
                compare(&before, &now)
            }
            Err(err) => {
                diagnostics::fault("Tests nicht verglichen", err);
                Vec::new()
            }
        }
    }

    /// Übrig gebliebene Konfliktzeichen (ADR-0102). Auch dafür läuft kein Code.
    fn leftovers(&self) -> Option<CheckResult> {
        let start = self.start.as_deref()?;
        match Repo::open(&self.path).and_then(|repo| repo.leftovers_since(start)) {
            Ok(found) => unresolved(&found),
            Err(err) => {
                diagnostics::fault("Konfliktzeichen nicht gesucht", err);
                None
            }
        }
    }

    /// Richtet die Kopie ein, falls das für das Projekt eingestellt ist. Ohne
    /// Einrichtung würde der Agent nur Geld verbrauchen, deshalb endet der Lauf
    /// hier, wenn sie scheitert.
    pub fn set_up(&self, run: &SetupRun<'_>) -> Result<(), FlowError> {
        if !self.needs_setup {
            return Ok(());
        }
        let report = self
            .copies
            .set_up(self.repo, &self.name, run)
            .map_err(|err| match err {
                CopyError::Untrusted(why) => FlowError::Untrusted(why.to_string()),
                err => FlowError::Workspace(err.to_string()),
            })?;
        if report.success {
            return Ok(());
        }
        if report.cancelled {
            return Err(FlowError::Cancelled);
        }
        let command = report.failed.unwrap_or_default();
        let reason = if report.timed_out {
            "Die Einrichtung der Arbeitskopie dauerte zu lange"
        } else {
            "Die Einrichtung der Arbeitskopie ist gescheitert"
        };
        let text = format!("{reason}: {command}\n\n{}", report.output);
        Err(FlowError::Workspace(text.trim_end().to_string()))
    }

    /// Spielt Pakete so ein, wie es für das Projekt eingestellt ist.
    pub fn supplier(&self) -> Result<Supplier, CopyError> {
        let supplier = self.copies.supplier(self.repo)?;
        Ok(supplier.already(self.needs_setup))
    }

    fn changes(&self) -> Result<BTreeSet<String>, GitError> {
        let worktree = self.repo.worktree(&self.name)?;
        Ok(worktree.changes.into_iter().collect())
    }

    /// Spielt fehlende Pakete ein. Was dabei an Dateien entsteht, zählt nicht
    /// als Arbeit des Agenten.
    fn supply(&self, checker: &dyn Checker) -> Result<Supply, FlowError> {
        let changes = || {
            self.changes()
                .map_err(|e| FlowError::Workspace(e.to_string()))
        };
        let before = changes()?;
        let supply = checker.supply();
        let after = changes()?;
        self.before
            .borrow_mut()
            .extend(after.difference(&before).cloned());
        Ok(supply)
    }

    /// Eigener Port der Kopie.
    pub fn port(&self) -> Option<u16> {
        self.copies.port(&self.path)
    }

    /// Der Auftrag samt dem, was der Agent über seine Kopie wissen muss.
    pub fn brief(&self, prompt: String) -> String {
        match self.copies.note(&self.path) {
            Some(note) => format!("{prompt}\n\n{note}"),
            None => prompt,
        }
    }

    /// Alles, was jetzt schon anders ist, stammt nicht vom Agenten.
    pub fn settle(&mut self) -> Result<(), GitError> {
        let now = self.changes()?;
        self.before.replace(now);
        Ok(())
    }

    /// Vom Agenten geänderte Dateien, auch wenn er sie gegen die Absprache
    /// selbst gesichert hat.
    fn changed(&self) -> Result<Vec<String>, GitError> {
        let worktree = self.repo.worktree(&self.name)?;
        let before = self.before.borrow();
        let mut files: BTreeSet<String> = worktree
            .changes
            .into_iter()
            .filter(|f| !before.contains(f))
            .collect();
        if worktree.ahead > 0 {
            let copy = Repo::open(&self.path)?;
            // Der Branch im Projekt kann älter sein als der Ausgangspunkt.
            let own = copy
                .log(worktree.ahead)?
                .into_iter()
                .take_while(|commit| Some(&commit.id) != self.start.as_ref());
            for commit in own {
                let detail = copy.commit_detail(&commit.id)?;
                files.extend(detail.files.into_iter().map(|f| f.path));
            }
        }
        Ok(files.into_iter().collect())
    }

    /// Räumt auf und liefert den Namen der Arbeitskopie, falls darin Arbeit
    /// steckt. Lässt sich das nicht feststellen, bleibt sie stehen.
    pub fn close(self) -> (Option<String>, Vec<String>) {
        match self.changed() {
            Ok(files) if files.is_empty() => {
                if let Err(err) = self.copies.remove(self.repo, &self.name, None) {
                    crate::diagnostics::fault("Leere Arbeitskopie nicht entfernt", err);
                }
                (None, files)
            }
            Ok(files) => (Some(self.name), files),
            Err(_) => (Some(self.name), Vec::new()),
        }
    }
}

/// Ein Lauf, der in der Arbeitskopie ändern darf. Prüft danach und lässt einmal
/// nachbessern. Bleibt etwas rot, steht das im Ergebnis; verworfen wird nichts.
///
/// Code aus der Arbeitskopie startet nur bei einem Lauf nach Zeitplan. Nach einem
/// Ereignis könnte ein fremder Text den Agenten dazu gebracht haben, einen Test
/// zu schreiben, der Schaden anrichtet.
pub fn change(
    agent: &mut dyn Agent,
    prompt: String,
    cause: Cause,
    desk: &Desk<'_>,
    checker: &dyn Checker,
    cancel: &AtomicBool,
) -> Result<Outcome, FlowError> {
    revise(
        agent,
        prompt,
        cause == Cause::Schedule,
        desk,
        checker,
        cancel,
    )
}

/// Wie [`change`]. `run_code` sagt, ob Prüfungen den Code der Kopie ausführen.
pub fn revise(
    agent: &mut dyn Agent,
    prompt: String,
    run_code: bool,
    desk: &Desk<'_>,
    checker: &dyn Checker,
    cancel: &AtomicBool,
) -> Result<Outcome, FlowError> {
    let changed = || {
        desk.changed()
            .map_err(|e| FlowError::Workspace(e.to_string()))
    };
    let mut prompt = prompt;
    if run_code {
        // Vor dem Agenten, damit auch er die Tests laufen lassen kann.
        let supply = desk.supply(checker)?;
        if !supply.gaps.is_empty() {
            prompt = format!("{prompt}\n\n{WITHOUT}");
        }
    }
    let mut report = ask(agent, prompt, false, cancel)?;
    let mut files = changed()?;
    if files.is_empty() {
        return Ok(Outcome {
            report,
            ..Outcome::default()
        });
    }
    let mut verdict = verify(desk, &files, run_code, checker, cancel)?;
    if !verdict.clean() {
        let failures = crate::flow::failure_report(&verdict.failures);
        let prompt = follow_up(&failures, &verdict.secrets);
        match ask(agent, prompt, false, cancel) {
            Ok(better) => {
                if !better.is_empty() {
                    report = better;
                }
                files = changed()?;
                verdict = verify(desk, &files, run_code, checker, cancel)?;
            }
            Err(FlowError::Cancelled) => return Err(FlowError::Cancelled),
            // Die Arbeit ist da, nur das Nachbessern ging nicht. Der Bericht
            // und die roten Prüfungen sagen, wie es steht.
            Err(err) => report = format!("{report}\n\n{err}"),
        }
    }
    Ok(Outcome {
        report,
        files,
        checks: verdict.notes,
        ..Outcome::default()
    })
}

struct Verdict {
    notes: Vec<CheckNote>,
    failures: Vec<crate::flow::CheckResult>,
    secrets: Vec<String>,
}

impl Verdict {
    fn clean(&self) -> bool {
        self.failures.is_empty() && self.secrets.is_empty()
    }
}

fn verify(
    desk: &Desk<'_>,
    files: &[String],
    run_code: bool,
    checker: &dyn Checker,
    cancel: &AtomicBool,
) -> Result<Verdict, FlowError> {
    let stopped = || {
        if cancel.load(Ordering::Relaxed) {
            Err(FlowError::Cancelled)
        } else {
            Ok(())
        }
    };
    let secrets: Vec<String> = files
        .iter()
        .filter_map(|f| Some((f, fs::read_to_string(desk.path.join(f)).ok()?)))
        .flat_map(|(f, text)| scan_secrets(f, &text))
        .map(|s| format!("{}:{} ({})", s.file, s.line, s.rule))
        .collect();
    let mut verdict = Verdict {
        notes: vec![CheckNote {
            name: SECRET_SCAN.into(),
            outcome: if secrets.is_empty() {
                CheckOutcome::Passed
            } else {
                CheckOutcome::Failed
            },
            why: None,
        }],
        failures: Vec::new(),
        secrets,
    };
    // Hält ein neues Paket auf, läuft sein Code auch in keiner Prüfung.
    let gate = checker.gate();
    stopped()?;
    let gate = gate?;
    let held = gate.as_ref().is_some_and(|g| g.failed());
    let mut results: Vec<_> = gate.into_iter().collect();
    let supply = if run_code && !held {
        desk.supply(checker)?
    } else {
        Supply::default()
    };
    stopped()?;
    results.extend(supply.broken);
    for check in checker.checks().iter().filter(|_| !held) {
        let why = if !run_code {
            Some(NO_CODE)
        } else if let Some(gap) = supply.gaps.iter().find(|gap| gap.covers(check)) {
            Some(gap.why.as_str())
        } else {
            lacks_packages(check).then_some(NO_PACKAGES)
        };
        if let Some(why) = why {
            verdict.notes.push(CheckNote {
                name: check.name.clone(),
                outcome: CheckOutcome::Unavailable,
                why: Some(why.into()),
            });
            continue;
        }
        results.push(checker.run(check));
        stopped()?;
    }
    results.extend(desk.leftovers());
    let mut alarms = desk.lost_tests();
    alarms.extend(none_ran(&results));
    if !alarms.is_empty() {
        results.push(CheckResult {
            name: FEWER_TESTS.into(),
            outcome: CheckOutcome::Failed,
            output: losses(&alarms),
            count: None,
        });
    }
    for result in results {
        verdict.notes.push(CheckNote {
            name: result.name.clone(),
            outcome: result.outcome,
            why: (result.outcome == CheckOutcome::Unavailable)
                .then(|| result.output.lines().last().unwrap_or_default().to_string())
                .filter(|why| !why.is_empty()),
        });
        if result.failed() {
            verdict.failures.push(result);
        }
    }
    Ok(verdict)
}
