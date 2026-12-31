//! Speichert die Automationen und vergibt ihre Läufe.
//!
//! Ein Lauf wird vergeben, bevor der Agent startet: In einem einzigen atomaren
//! Schreibvorgang gilt der Termin oder das Ereignis als abgearbeitet und der
//! Lauf als begonnen. Stürzt die App danach ab, startet er deshalb nicht noch
//! einmal. Lieber fällt ein Lauf aus, als dass einer doppelt läuft.

use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

use super::events::{Batch, Event, finished};
use super::{
    Automation, AutomationError, Cause, Draft, Limits, Marks, Outcome, Run, RunStatus, Tally,
    Trigger, chain, schedule,
};
use crate::foreign::Hidden;
use crate::storage::{with_path_lock, write_atomic};

/// So viele Läufe je Automation bleiben nachlesbar.
pub(crate) const RUNS_KEPT: usize = 30;
/// Diese Ereignisse eines Laufs nennt der Auftrag, der Rest ist nur gezählt.
pub(super) const EVENTS_NAMED: usize = 50;
const HIDDEN_KEPT: usize = 20;

/// Ein Zeitpunkt auf der Weltuhr und auf der Uhr an der Wand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub unix: i64,
    pub local: NaiveDateTime,
}

impl Moment {
    pub fn now() -> Self {
        chrono::Local::now().into()
    }

    /// `None` bei Zeiten, die kein Kalender kennt.
    pub fn at(unix: i64) -> Option<Self> {
        chrono::DateTime::from_timestamp(unix, 0)
            .map(|time| time.with_timezone(&chrono::Local).into())
    }

    fn day(self) -> String {
        self.local.format("%Y-%m-%d").to_string()
    }

    fn month(self) -> String {
        self.local.format("%Y-%m").to_string()
    }
}

impl From<chrono::DateTime<chrono::Local>> for Moment {
    fn from(time: chrono::DateTime<chrono::Local>) -> Self {
        Self {
            unix: time.timestamp(),
            local: time.naive_local(),
        }
    }
}

/// Warum eine Automation gerade wartet, obwohl sie dran wäre. Der Termin oder
/// das Ereignis bleibt dabei offen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hold {
    /// Die erlaubten Läufe für heute sind verbraucht.
    RunsPerDay,
    /// Ihr eigenes Budget für diesen Monat ist verbraucht.
    Budget,
}

/// Ergebnis der Frage, ob ein Lauf beginnen darf.
#[derive(Debug, Clone, PartialEq)]
pub enum Claim {
    /// Dieser Lauf gehört jetzt dem Aufrufer. Er muss ihn mit
    /// [`AutomationStore::finish`] beenden.
    Run(Box<Automation>, Box<Run>),
    /// Nichts zu tun.
    Nothing,
    Held(Hold),
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    automations: Vec<Automation>,
}

impl Book {
    fn find(&mut self, id: &str) -> Result<&mut Automation, AutomationError> {
        let found = self.automations.iter_mut().find(|a| a.id == id);
        found.ok_or(AutomationError::Unknown)
    }

    /// Ab jetzt zählt nur noch Neues. Wartet `id` auf eine andere Automation,
    /// steht deren Stand gleich mit fest, sonst ginge ein Ende dazwischen verloren.
    fn start_over(&mut self, id: &str, now: Moment) -> Result<(), AutomationError> {
        let events = match self.find(id)?.draft.trigger.clone() {
            Trigger::After { automation } => {
                let found = self.find(&automation).ok();
                found.map(|a| finished(a, None).seen)
            }
            _ => None,
        };
        let a = self.find(id)?;
        a.problem = None;
        a.give_up(RunStatus::Cancelled);
        a.marks = Marks {
            slot: Some(now.local),
            events,
        };
        Ok(())
    }
}

impl Tally {
    /// Der Stand von heute und diesem Monat.
    fn at(&self, now: Moment) -> Tally {
        let (day, month) = (now.day(), now.month());
        let same_month = self.month == month;
        Tally {
            runs: if self.day == day { self.runs } else { 0 },
            usd: if same_month { self.usd } else { 0.0 },
            tokens: if same_month { self.tokens } else { 0 },
            day,
            month,
        }
    }

    fn over_budget(&self, limits: &Limits) -> bool {
        limits.monthly_usd.is_some_and(|max| self.usd >= max)
            || limits.monthly_tokens.is_some_and(|max| self.tokens >= max)
    }
}

impl Automation {
    /// Was einen Lauf jetzt verhindern würde.
    pub fn hold(&self, now: Moment) -> Option<Hold> {
        let tally = self.tally.at(now);
        if tally.over_budget(&self.draft.limits) {
            Some(Hold::Budget)
        } else if tally.runs >= self.draft.limits.runs_per_day {
            Some(Hold::RunsPerDay)
        } else {
            None
        }
    }

    /// Ist nach Zeitplan ein Lauf fällig? Vergeben wird er damit noch nicht.
    pub fn due(&self, now: Moment) -> bool {
        matches!(self.slot(now), Ok(Some(_)))
    }

    /// Der fällige Termin. `Err`, wenn der gespeicherte Stand nicht stimmen kann.
    pub(super) fn slot(&self, now: Moment) -> Result<Option<NaiveDateTime>, ()> {
        let trigger = &self.draft.trigger;
        if trigger.is_event() || !self.enabled || self.running() {
            return Ok(None);
        }
        match self.marks.slot {
            Some(last) if schedule::plausible(last, now.local) => Ok(trigger.due(last, now.local)),
            _ => Err(()),
        }
    }

    /// Verbrauch in diesem Monat und Läufe von heute.
    pub fn tally(&self, now: Moment) -> Tally {
        self.tally.at(now)
    }

    /// Beginnt einen Lauf, der zu den erlaubten von heute zählt.
    fn begin_counted(&mut self, cause: Cause, events: &[Event], now: Moment) -> Run {
        let run = self.begin(cause, events, now);
        self.tally.runs += 1;
        run
    }

    pub(super) fn begin(&mut self, cause: Cause, events: &[Event], now: Moment) -> Run {
        self.counter += 1;
        self.tally = self.tally.at(now);
        let mut hidden: Vec<Hidden> = Vec::new();
        for item in events.iter().take(EVENTS_NAMED).flat_map(|e| &e.hidden) {
            if hidden.len() < HIDDEN_KEPT && !hidden.contains(item) {
                hidden.push(item.clone());
            }
        }
        let run = Run {
            id: format!("{}-{}", self.id, self.counter),
            started: now.unix,
            finished: None,
            cause,
            status: RunStatus::Running,
            slot: None,
            again: false,
            subjects: events
                .iter()
                .take(EVENTS_NAMED)
                .map(|e| crate::harness::shorten(&e.title, 140))
                .collect(),
            more: events.len().saturating_sub(EVENTS_NAMED),
            hidden,
            outcome: Outcome::default(),
        };
        self.runs.insert(0, run.clone());
        self.runs.truncate(RUNS_KEPT);
        run
    }

    /// Hält das Ergebnis eines Laufs fest und bucht seinen Verbrauch.
    pub(super) fn settle(&mut self, run: &str, status: RunStatus, outcome: Outcome, now: Moment) {
        let mut tally = self.tally.at(now);
        tally.usd += outcome.cost_usd.unwrap_or_default();
        tally.tokens += outcome.tokens.map_or(0, |t| t.total());
        self.tally = tally;
        if let Some(found) = self.runs.iter_mut().find(|r| r.id == run) {
            found.status = status;
            found.finished = Some(now.unix);
            found.outcome = outcome;
        }
    }
}

pub struct AutomationStore {
    path: PathBuf,
}

impl AutomationStore {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }

    fn load(&self) -> Result<Book, AutomationError> {
        crate::damaged::read(&self.path).map_err(|e| AutomationError::Unreadable(e.to_string()))
    }

    fn change<T>(
        &self,
        work: impl FnOnce(&mut Book) -> Result<T, AutomationError>,
    ) -> Result<T, AutomationError> {
        with_path_lock(&self.path, || {
            let mut book = self.load()?;
            let out = work(&mut book)?;
            let text = serde_json::to_string_pretty(&book)
                .map_err(|e| AutomationError::Io(e.to_string()))?;
            write_atomic(&self.path, text.as_bytes())
                .map_err(|e| AutomationError::Io(e.to_string()))?;
            Ok(out)
        })
    }

    pub(super) fn with<T>(
        &self,
        id: &str,
        work: impl FnOnce(&mut Automation) -> Result<T, AutomationError>,
    ) -> Result<T, AutomationError> {
        self.change(|book| work(book.find(id)?))
    }

    pub fn list(&self) -> Result<Vec<Automation>, AutomationError> {
        Ok(self.load()?.automations)
    }

    pub fn get(&self, id: &str) -> Result<Automation, AutomationError> {
        let mut all = self.load()?.automations;
        let at = all.iter().position(|a| a.id == id);
        Ok(all.swap_remove(at.ok_or(AutomationError::Unknown)?))
    }

    /// Legt eine Automation an, ausgeschaltet, damit vorher ein Probelauf
    /// möglich ist.
    pub fn create(&self, draft: Draft, now: Moment) -> Result<Automation, AutomationError> {
        let draft = draft.checked()?;
        self.change(|book| {
            let mut number = now.unix;
            while book.automations.iter().any(|a| a.id == number.to_string()) {
                number += 1;
            }
            let automation = Automation {
                id: number.to_string(),
                draft,
                enabled: false,
                created: now.unix,
                marks: Marks::default(),
                tally: Tally::default(),
                problem: None,
                counter: 0,
                again: None,
                runs: Vec::new(),
            };
            book.automations.push(automation.clone());
            chain::check(&book.automations, &automation.id)?;
            Ok(automation)
        })
    }

    /// Übernimmt geänderte Angaben. Bei einem anderen Auslöser zählt nur, was ab
    /// jetzt geschieht. Das Projekt bleibt.
    pub fn edit(&self, id: &str, draft: Draft, now: Moment) -> Result<Automation, AutomationError> {
        let draft = draft.checked()?;
        self.change(|book| {
            let a = book.find(id)?;
            if a.running() {
                return Err(AutomationError::Busy);
            }
            let fresh = a.draft.trigger != draft.trigger;
            let project = a.draft.project.clone();
            a.draft = Draft { project, ..draft };
            if fresh {
                book.start_over(id, now)?;
            }
            chain::check(&book.automations, id)?;
            book.find(id).map(|a| a.clone())
        })
    }

    /// Schaltet ein oder aus. Was während der Pause geschah, wird nicht
    /// nachgeholt.
    pub fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
        now: Moment,
    ) -> Result<Automation, AutomationError> {
        self.change(|book| {
            let a = book.find(id)?;
            if enabled && !a.enabled {
                // Die Datei könnte aus einer fremden Sicherung stammen.
                a.draft = a.draft.clone().checked()?;
                chain::check(&book.automations, id)?;
                book.start_over(id, now)?;
            }
            let a = book.find(id)?;
            if !enabled {
                a.give_up(RunStatus::Cancelled);
            }
            a.enabled = enabled;
            Ok(a.clone())
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), AutomationError> {
        self.change(|book| {
            let at = book
                .automations
                .iter()
                .position(|a| a.id == id)
                .ok_or(AutomationError::Unknown)?;
            if book.automations[at].running() {
                return Err(AutomationError::Busy);
            }
            book.automations.remove(at);
            Ok(())
        })
    }

    /// Beim Start der App: Was noch als laufend gilt, brach mit ihr ab.
    pub fn recover(&self, now: Moment) -> Result<Vec<Automation>, AutomationError> {
        if !self.load()?.automations.iter().any(Automation::running) {
            return Ok(Vec::new());
        }
        self.change(|book| {
            let mut broken = Vec::new();
            for a in book.automations.iter_mut().filter(|a| a.running()) {
                for run in &mut a.runs {
                    if run.status == RunStatus::Running {
                        run.status = RunStatus::Interrupted;
                        run.finished = Some(now.unix);
                    }
                }
                broken.push(a.clone());
            }
            Ok(broken)
        })
    }

    /// Vergibt den fälligen Termin, falls es einen gibt.
    pub fn claim_slot(&self, id: &str, now: Moment) -> Result<Claim, AutomationError> {
        // Fast immer ist nichts fällig. Dann bleibt die Datei unberührt.
        if self.get(id)?.slot(now) == Ok(None) {
            return Ok(Claim::Nothing);
        }
        self.with(id, |a| {
            let slot = match a.slot(now) {
                Ok(Some(slot)) => slot,
                Ok(None) => return Ok(Claim::Nothing),
                Err(()) => {
                    a.marks.slot = Some(now.local);
                    return Ok(Claim::Nothing);
                }
            };
            if let Some(hold) = a.hold(now) {
                return Ok(Claim::Held(hold));
            }
            a.marks.slot = Some(slot);
            a.problem = None;
            // Der neue Termin ersetzt eine Wiederholung, die noch aussteht.
            a.again = None;
            let mut run = a.begin_counted(Cause::Schedule, &[], now);
            run.slot = Some(slot);
            a.runs[0].slot = Some(slot);
            Ok(Claim::Run(Box::new(a.clone()), Box::new(run)))
        })
    }

    /// Vergibt einen Lauf für alles Neue aus `batch`. `known` ist der Stand, von
    /// dem der Blick ausging: Hat sich inzwischen etwas geändert, gilt er nicht.
    pub fn claim_events(
        &self,
        known: &Automation,
        batch: &Batch,
        now: Moment,
    ) -> Result<Claim, AutomationError> {
        let nothing_new = known.marks.events.as_ref() == Some(&batch.seen);
        if batch.events.is_empty() && nothing_new && known.problem.is_none() {
            return Ok(Claim::Nothing);
        }
        self.with(&known.id, |a| {
            if !a.enabled || a.marks != known.marks || a.draft.trigger != known.draft.trigger {
                return Ok(Claim::Nothing);
            }
            // Bis zur Wiederholung bleibt Neues offen: Es stieße an dieselbe Grenze.
            if a.again.is_some() {
                return Ok(Claim::Nothing);
            }
            a.problem = None;
            let Some(first) = batch.events.first() else {
                a.marks.events = Some(batch.seen.clone());
                return Ok(Claim::Nothing);
            };
            if a.running() {
                return Ok(Claim::Nothing);
            }
            if let Some(hold) = a.hold(now) {
                return Ok(Claim::Held(hold));
            }
            a.marks.events = Some(batch.seen.clone());
            let run = a.begin_counted(first.cause, &batch.events, now);
            Ok(Claim::Run(Box::new(a.clone()), Box::new(run)))
        })
    }

    /// Vergibt einen Probelauf. Er verbraucht weder Termin noch Ereignis und
    /// zählt nicht zu den Läufen von heute, wohl aber zum Budget.
    pub fn claim_trial(
        &self,
        id: &str,
        example: Option<&Event>,
        now: Moment,
    ) -> Result<Claim, AutomationError> {
        self.with(id, |a| {
            if a.running() {
                return Err(AutomationError::Busy);
            }
            if a.hold(now) == Some(Hold::Budget) {
                return Ok(Claim::Held(Hold::Budget));
            }
            let run = a.begin(Cause::Trial, example.map_or(&[], std::slice::from_ref), now);
            Ok(Claim::Run(Box::new(a.clone()), Box::new(run)))
        })
    }

    /// Hält fest, warum sich gerade nicht nachsehen lässt.
    pub fn trouble(&self, id: &str, problem: &str) -> Result<(), AutomationError> {
        if self.get(id)?.problem.as_deref() == Some(problem) {
            return Ok(());
        }
        self.with(id, |a| {
            a.problem = Some(problem.to_string());
            Ok(())
        })
    }

    /// Beendet einen Lauf und bucht seinen Verbrauch.
    pub fn finish(
        &self,
        run: &str,
        status: RunStatus,
        outcome: Outcome,
        now: Moment,
    ) -> Result<Automation, AutomationError> {
        self.with(automation_of(run), |a| {
            a.settle(run, status, outcome, now);
            Ok(a.clone())
        })
    }
}

/// Die Automation, zu der ein Lauf gehört.
pub(super) fn automation_of(run: &str) -> &str {
    run.rsplit_once('-').map_or(run, |(id, _)| id)
}

/// Fassung für die Sicherung der App-Daten: ohne Berichte, die Vertrauliches
/// enthalten können, und ausgeschaltet. Mit altem Stand würde eine
/// zurückgespielte Automation sonst Erledigtes noch einmal erledigen.
pub fn portable(text: &str) -> Option<String> {
    let mut book: Book = serde_json::from_str(text).ok()?;
    for a in &mut book.automations {
        a.enabled = false;
        a.marks = Marks::default();
        a.tally = Tally::default();
        a.problem = None;
        a.again = None;
        a.runs.clear();
    }
    serde_json::to_string_pretty(&book).ok()
}
