//! Nach einer Nutzungsgrenze beginnt ein Lauf einmal neu (ADR-0152). Wann, steht
//! an der Automation selbst, damit Lauf und Vormerkung sich in einem einzigen
//! Schreibvorgang ändern. Die Regeln für Zeiten teilt sie sich mit Sitzungen und
//! Pins ([`crate::history::restart_at`]).

use chrono::{Duration, NaiveDateTime};
use serde::{Deserialize, Serialize};

use super::events::Event;
use super::store::automation_of;
use super::{
    Automation, AutomationError, AutomationStore, Cause, Claim, Hold, Moment, Outcome, Run,
    RunStatus, brief,
};
use crate::history::{restart_at, too_late};

const MISSED: &str = "Nach der Nutzungsgrenze konnte zwölf Stunden lang kein Lauf beginnen. \
                      Deshalb wird er nicht mehr wiederholt.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Again {
    /// Unix-Sekunden.
    at: i64,
    /// Der Lauf, der an die Grenze stieß.
    run: String,
    cause: Cause,
    slot: Option<NaiveDateTime>,
    /// Der Anlass. Der Dienst nennt ihn kein zweites Mal.
    events: Vec<Event>,
}

impl Automation {
    /// Wann der Lauf, der an eine Nutzungsgrenze stieß, neu beginnt.
    pub fn resumes(&self) -> Option<i64> {
        self.again.as_ref().map(|again| again.at)
    }

    /// Ist die Wiederholung dran? Ein fälliger Termin geht vor, er bringt
    /// denselben Auftrag. Vergeben wird sie damit noch nicht.
    pub fn due_again(&self, now: Moment) -> bool {
        self.resumes()
            .is_some_and(|at| at <= now.unix && !too_late(at, now.unix))
            && self.may_repeat(now)
    }

    fn may_repeat(&self, now: Moment) -> bool {
        self.enabled && !self.running() && !self.due(now)
    }

    /// Es gibt keine Wiederholung mehr, und der Lauf endet doch mit `status`.
    pub(super) fn give_up(&mut self, status: RunStatus) {
        if let Some(again) = self.again.take()
            && let Some(run) = self.runs.iter_mut().find(|r| r.id == again.run)
        {
            run.status = status;
        }
    }

    /// Merkt die Wiederholung vor, wenn sie erlaubt ist und vor dem nächsten
    /// Termin liegt.
    fn postpone(&mut self, run: &str, events: &[Event], until: Option<i64>, now: Moment) {
        let Some(at) = restart_at(until, now.unix) else {
            return;
        };
        let then = now.local + Duration::seconds(at - now.unix);
        let sooner = self.next_slot(now.local).is_some_and(|slot| slot <= then);
        if sooner || !self.may_repeat(now) {
            return;
        }
        let Some(found) = self.runs.iter_mut().find(|r| r.id == run) else {
            return;
        };
        // Vor dem Probelauf sitzt der Mensch, und öfter als einmal wird nichts wiederholt.
        if found.again || found.cause == Cause::Trial {
            return;
        }
        found.status = RunStatus::Postponed;
        self.again = Some(Again {
            at,
            run: found.id.clone(),
            cause: found.cause,
            slot: found.slot,
            events: brief::essence(events),
        });
    }
}

impl AutomationStore {
    /// Beendet einen Lauf an einer Nutzungsgrenze bis `until`. Danach ist er
    /// vertagt oder, wenn ihn nichts wiederholt, gescheitert.
    pub fn limited(
        &self,
        run: &str,
        events: &[Event],
        until: Option<i64>,
        outcome: Outcome,
        now: Moment,
    ) -> Result<Automation, AutomationError> {
        self.with(automation_of(run), |a| {
            a.settle(run, RunStatus::Failed, outcome, now);
            a.postpone(run, events, until, now);
            Ok(a.clone())
        })
    }

    /// Vergibt die fällige Wiederholung samt ihrem Anlass. Zu den Läufen von
    /// heute zählt sie nicht, denn der erste hat nichts gebracht.
    pub fn claim_again(
        &self,
        id: &str,
        now: Moment,
    ) -> Result<(Claim, Vec<Event>), AutomationError> {
        let nothing = (Claim::Nothing, Vec::new());
        if !self.get(id)?.due_again(now) {
            return Ok(nothing);
        }
        self.with(id, |a| {
            if !a.due_again(now) {
                return Ok(nothing);
            }
            if a.hold(now) == Some(Hold::Budget) {
                return Ok((Claim::Held(Hold::Budget), Vec::new()));
            }
            let Some(again) = a.again.take() else {
                return Ok(nothing);
            };
            a.problem = None;
            a.begin(again.cause, &again.events, now);
            a.runs[0].slot = again.slot;
            a.runs[0].again = true;
            let run = a.runs[0].clone();
            Ok((Claim::Run(Box::new(a.clone()), Box::new(run)), again.events))
        })
    }

    /// Der Mensch will die Wiederholung nicht.
    pub fn skip_again(&self, id: &str) -> Result<Automation, AutomationError> {
        self.with(id, |a| {
            a.give_up(RunStatus::Cancelled);
            Ok(a.clone())
        })
    }

    /// Lag die Wiederholung zu lange zurück, gilt der Lauf als gescheitert.
    /// Zurück kommt er nur, wenn das gerade geschah.
    pub fn expire(
        &self,
        id: &str,
        now: Moment,
    ) -> Result<Option<(Automation, Run)>, AutomationError> {
        let gone = |a: &Automation| {
            a.resumes().is_some_and(|at| too_late(at, now.unix)) && a.may_repeat(now)
        };
        if !gone(&self.get(id)?) {
            return Ok(None);
        }
        self.with(id, |a| {
            if !gone(a) {
                return Ok(None);
            }
            let id = a.again.as_ref().map(|again| again.run.clone());
            a.give_up(RunStatus::Failed);
            a.problem = None;
            let run = a.runs.iter_mut().find(|r| Some(&r.id) == id.as_ref());
            let run = run.map(|run| {
                run.outcome.report = MISSED.into();
                run.clone()
            });
            Ok(run.map(|run| (a.clone(), run)))
        })
    }
}
