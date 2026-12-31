//! Eigene Vorschläge zerlegen und frisch halten (ADR-0156). Wird die CI eines
//! Sammel-Updates rot, sucht der Autopilot durch Halbieren das Paket, an dem es
//! liegt, legt es zurück und bringt den Rest grün durch. Veraltet ein Vorschlag,
//! baut er ihn auf dem neuesten Stand neu. Beides geschieht im selben Vorschlag
//! und nie, wenn dort ein fremder Commit liegt.

use serde::{Deserialize, Serialize};

use super::merge::{Hold, OwnProposal, Service, Size, change, gone, load, state_of};
use super::store::{AutopilotStore, ProjectAutopilot};
use super::verdict::{NOTHING_LEFT, OUTDATED, verdict};
use crate::care::{Scope, Step};
use crate::ciwatch::safe_to_restart;
use crate::forge::{CiCheck, CiState, Forge, ForgeError, Gate, PullState, Standing};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// So viele weitere CI-Läufe darf die Suche je Vorschlag auslösen, samt dem
/// Neustart am Anfang und dem Lauf am Ende.
pub const MOST_RUNS: u8 = 10;
/// So lange zählt ein Ergebnis noch nicht: Manche Prüfungen melden sich spät.
const SETTLED: i64 = 10 * MINUTE;
/// So lange wartet die Suche, bis neben roten auch die übrigen Prüfungen fertig
/// sind. GitHub startet nur beendete Läufe neu.
const REST: i64 = 6 * HOUR;
/// So lange ruht der Vorschlag, wenn hier etwas nicht klappte.
const AFTER_ERROR: i64 = HOUR;
/// Meldet sich so lange keine Prüfung, endet die Suche.
const SILENT: i64 = DAY;
/// So alt darf ein Vorschlag werden, bevor er neu gebaut wird.
const STALE: i64 = 7 * DAY;
/// So viele Teile werden höchstens einzeln versucht, wenn Halbieren nicht geht.
const MOST_SINGLE: usize = 8;
/// So viele zurückgelegte Pakete bleiben je Projekt stehen.
const MOST_SHELVED: usize = 50;

/// Woraus ein Vorschlag entstanden ist. Damit lässt er sich genau so, aber mit
/// weniger Paketen, noch einmal bauen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    /// Commit des Hauptzweigs, auf dem er steht.
    pub start: String,
    /// Stand der Paketverzeichnisse, Sekunden seit 1970-01-01 UTC.
    pub as_of: i64,
    pub steps: Vec<Step>,
}

/// Die laufende Suche nach dem Paket, an dem die CI scheitert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    /// Alles, was der Vorschlag am Anfang enthielt.
    pub(super) whole: Vec<Step>,
    /// Damit war die CI grün. Leer steht für den Hauptzweig.
    pub(super) good: Vec<Step>,
    /// Damit war sie rot. Leer, solange der Rest nach einem Fund geprüft wird.
    bad: Vec<Step>,
    /// Lief die CI schon einmal grün? Sonst liegt es womöglich gar nicht an
    /// einem Paket.
    seen_green: bool,
    pub culprits: Vec<Step>,
    /// Prüfungen, die zuletzt rot waren.
    pub(super) checks: Vec<String>,
}

/// Ein zurückgelegtes Paket. Es kommt erst wieder dran, wenn eine andere
/// Version erscheint oder der Mensch es freigibt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelved {
    pub step: Step,
    /// Prüfungen, die mit dieser Version rot waren.
    pub checks: Vec<String>,
    /// Vorschlag, in dem es auffiel.
    pub url: String,
    pub at: i64,
}

/// Was ein neuer Bau enthalten soll.
#[derive(Debug, Clone)]
pub struct Order {
    /// Commit, auf dem gebaut wird.
    pub start: String,
    pub as_of: i64,
    pub scope: Scope,
}

/// Ein fertig gebauter Stand, noch nicht übertragen.
#[derive(Debug, Clone)]
pub struct Built {
    pub sha: String,
    pub size: Size,
    pub steps: Vec<Step>,
}

/// Baut Vorschläge auf diesem Rechner.
pub trait Yard {
    /// `None`, wenn mit diesem Auftrag nichts zu aktualisieren bleibt.
    fn build(&self, order: &Order) -> Result<Option<Built>, String>;
    /// Ersetzt den Stand von `branch`, aber nur, wenn er noch bei `expected`
    /// steht. Das prüft der Dienst selbst.
    fn replace(&self, branch: &str, expected: &str, sha: &str) -> Result<(), String>;
}

/// Was dafür vom Git-Dienst dazukommt.
pub trait Desk: Service {
    /// Startet rote Prüfungen neu, wenn das nichts ausliefert.
    fn rerun(&self, sha: &str, checks: &[CiCheck]) -> Result<bool, ForgeError>;
    fn comment(&self, number: u64, text: &str) -> Result<(), ForgeError>;
    fn close(&self, number: u64, text: &str) -> Result<(), ForgeError>;
}

impl Desk for (&dyn Forge, &str) {
    fn rerun(&self, sha: &str, checks: &[CiCheck]) -> Result<bool, ForgeError> {
        let scope = self.0.can_rerun_ci().then(|| self.0.rerun_scope());
        if !safe_to_restart(scope, checks, false, false) {
            return Ok(false);
        }
        Ok(self.0.rerun_ci(self.1, sha)? > 0)
    }
    fn comment(&self, number: u64, text: &str) -> Result<(), ForgeError> {
        self.0.comment_on_pull_request(self.1, number, text)
    }
    fn close(&self, number: u64, text: &str) -> Result<(), ForgeError> {
        self.0.close_with_comment(self.1, number, true, text)
    }
}

/// Der Auftrag für ein neues Sammel-Update: alles außer Zurückgelegtem.
pub fn without_shelved(shelved: &[Shelved]) -> Scope {
    Scope {
        only: None,
        without: shelved.iter().map(|s| s.step.clone()).collect(),
    }
}

/// Kümmert sich um den offenen eigenen Vorschlag. Höchstens ein Schritt je
/// Aufruf, danach ist erst wieder die CI dran.
pub fn mend(
    store: &AutopilotStore,
    project: &str,
    desk: &impl Desk,
    yard: &impl Yard,
    now: i64,
) -> Result<(), String> {
    let entry = load(store, project)?;
    let Some(own) = entry.pending.clone().filter(|_| entry.settings.mends()) else {
        return Ok(());
    };
    if own.asked.is_some() {
        return Ok(()); // Er wird gerade zusammengeführt.
    }
    let standing = match desk.standing(own.number) {
        Err(ForgeError::Unsupported(_)) => return Ok(()),
        Err(ForgeError::NotFound) => return gone(store, project, &own).map(|_| ()),
        other => other.map_err(|e| e.to_string())?,
    };
    if standing.state != PullState::Open {
        return gone(store, project, &own).map(|_| ());
    }
    let mut work = Work {
        store,
        project,
        desk,
        yard,
        entry,
        own,
        now,
    };
    work.settle(&standing)?;
    if now < work.own.rest_until {
        return Ok(());
    }
    // Ab hier gilt: Ein fremder Commit, ein anderes Ziel oder ein Entwurf
    // heißt, dass ein Mensch übernommen hat.
    if work.own.is_foreign(&standing) || standing.draft {
        return Ok(());
    }
    let checks = desk.checks(&work.own.sha).map_err(|e| e.to_string())?;
    let done = work.go(&standing, &checks);
    if done.is_err() {
        // Bauen kostet Zeit, das soll nicht alle zehn Minuten scheitern.
        work.change(|own| own.rest_until = now + AFTER_ERROR)?;
    }
    done
}

struct Work<'a, D, Y> {
    store: &'a AutopilotStore,
    project: &'a str,
    desk: &'a D,
    yard: &'a Y,
    entry: ProjectAutopilot,
    own: OwnProposal,
    now: i64,
}

impl<D: Desk, Y: Yard> Work<'_, D, Y> {
    fn go(&mut self, standing: &Standing, checks: &[CiCheck]) -> Result<(), String> {
        let state = crate::forge::CiStatus::from_checks(checks).state;
        let age = self.now - self.own.opened;
        if let Some(search) = self.own.search.clone() {
            return match state {
                CiState::Failure => self.found_red(search, checks),
                CiState::Success if age < SETTLED => Ok(()),
                CiState::Success if checks.iter().all(|c| c.skipped) => self.give_up(search),
                CiState::Success => self.found_green(search),
                CiState::None if age > SILENT => self.give_up(search),
                _ => Ok(()),
            };
        }
        match state {
            CiState::Pending => return Ok(()),
            // War schon der Hauptzweig rot, liegt es nicht an den Paketen.
            CiState::Failure
                if self.searchable()
                    && self.base_state(&self.own.made.start)? != CiState::Failure =>
            {
                return self.begin(checks);
            }
            _ => {}
        }
        self.freshen(standing, state)
    }

    fn searchable(&self) -> bool {
        !self.own.stuck && !self.own.made.steps.is_empty() && self.own.runs < MOST_RUNS
    }

    fn base_state(&self, sha: &str) -> Result<CiState, String> {
        state_of(self.desk, sha).map_err(|e| e.to_string())
    }

    /// Rot kann Zufall sein. Deshalb laufen die roten Prüfungen erst noch einmal.
    fn begin(&mut self, checks: &[CiCheck]) -> Result<(), String> {
        let running = checks.iter().any(|c| c.state == CiState::Pending);
        match self.own.rerun {
            None if running && self.now - self.own.opened < REST => return Ok(()),
            None => {
                self.own.rerun = Some(self.now);
                self.own.runs += 1;
                self.save()?;
                match self.desk.rerun(&self.own.sha, checks) {
                    Ok(true) => return Ok(()),
                    // Geht nicht oder darf nicht: Dann gilt das erste Ergebnis.
                    _ => {
                        self.own.rerun = Some(self.now - SETTLED);
                        self.own.runs -= 1;
                    }
                }
            }
            Some(at) if self.now - at < SETTLED => return Ok(()),
            Some(_) => {}
        }
        let whole = self.own.made.steps.clone();
        let seen_green = self.base_state(&self.own.made.start)? == CiState::Success;
        self.advance(Search {
            bad: whole.clone(),
            whole,
            good: Vec::new(),
            seen_green,
            culprits: Vec::new(),
            checks: red_names(checks),
        })
    }

    fn found_red(&mut self, mut search: Search, checks: &[CiCheck]) -> Result<(), String> {
        search.bad = self.own.made.steps.clone();
        search.checks = red_names(checks);
        self.advance(search)
    }

    fn found_green(&mut self, mut search: Search) -> Result<(), String> {
        search.good = self.own.made.steps.clone();
        search.seen_green = true;
        if search.bad.is_empty() {
            return self.finish(search);
        }
        self.advance(search)
    }

    /// Der nächste Schritt: weiter eingrenzen oder nach einem Fund den Rest
    /// prüfen.
    fn advance(&mut self, mut search: Search) -> Result<(), String> {
        let suspects = missing(&search.bad, &search.good);
        if suspects.len() > 1 {
            if !self.may_probe() {
                return self.give_up(search);
            }
            if let Some(built) = self.separate(&search, &suspects)? {
                return self.show(built, Some(search));
            }
        }
        // Eines, oder mehrere, die nur zusammen gehen.
        search.culprits.extend(suspects);
        let rest = missing(&search.whole, &search.culprits);
        if missing(&rest, &search.good).is_empty() {
            return self.finish(search);
        }
        let built = self.build_only(&rest)?;
        let Some(built) = built.filter(|b| b.steps != search.good) else {
            return self.finish(search);
        };
        if !self.may_probe() {
            return self.give_up(search);
        }
        search.bad = Vec::new();
        self.show(built, Some(search))
    }

    /// Der letzte erlaubte Lauf bleibt für den Stand, der am Ende dasteht.
    fn may_probe(&self) -> bool {
        self.own.runs + 1 < MOST_RUNS
    }

    /// Ein Stand, der einen Teil der Verdächtigen enthält, aber nicht alle.
    /// `None`, wenn sie sich nur gemeinsam bewegen lassen.
    fn separate(&self, search: &Search, suspects: &[Step]) -> Result<Option<Built>, String> {
        let (left, right) = suspects.split_at(suspects.len() / 2);
        let singles = suspects.chunks(1).take(MOST_SINGLE);
        let mut parts = vec![left, right];
        if suspects.len() > 2 {
            parts.extend(singles);
        }
        for part in parts {
            let wanted: Vec<Step> = search.good.iter().chain(part).cloned().collect();
            let built = self.build_only(&wanted)?;
            if let Some(built) = built.filter(|b| {
                !missing(&b.steps, &search.good).is_empty()
                    && !missing(&search.bad, &b.steps).is_empty()
                    && search
                        .good
                        .iter()
                        .all(|g| b.steps.iter().any(|s| s.key() == g.key()))
            }) {
                return Ok(Some(built));
            }
        }
        Ok(None)
    }

    fn build_only(&self, steps: &[Step]) -> Result<Option<Built>, String> {
        self.yard.build(&Order {
            start: self.own.made.start.clone(),
            as_of: self.own.made.as_of,
            scope: Scope::only(steps),
        })
    }

    /// Der Rest ist grün. Er kommt in den Vorschlag, das Gefundene zurück.
    fn finish(&mut self, search: Search) -> Result<(), String> {
        if !search.seen_green {
            // Es war noch nie grün: Dann liegt es wohl nicht an den Paketen.
            return self.stuck(&search);
        }
        let (number, text) = (self.own.number, verdict(&search));
        if search.good.is_empty() {
            self.shelve(&search)?;
            self.desk
                .close(number, &format!("{text}\n\n{NOTHING_LEFT}"))
                .map_err(|e| e.to_string())?;
            return gone(self.store, self.project, &self.own).map(|_| ());
        }
        if self.own.made.steps == search.good {
            self.own.search = None;
            self.save()?;
        } else {
            let built = self.build_only(&search.good)?.ok_or_else(|| {
                "Der geprüfte Stand ließ sich nicht noch einmal bauen.".to_string()
            })?;
            self.show(built, None)?;
        }
        self.shelve(&search)?;
        // Der Vorschlag stimmt auch ohne den Kommentar.
        let _ = self.desk.comment(number, &text);
        Ok(())
    }

    /// Kein Lauf mehr übrig, oder die CI schweigt.
    fn give_up(&mut self, search: Search) -> Result<(), String> {
        if search.good.is_empty() {
            self.stuck(&search)
        } else {
            self.finish(search)
        }
    }

    /// Nichts gefunden: Der ganze Vorschlag kommt zurück, für den Menschen.
    fn stuck(&mut self, search: &Search) -> Result<(), String> {
        self.own.stuck = true;
        if self.own.made.steps != search.whole
            && let Some(built) = self.build_only(&search.whole)?
        {
            return self.show(built, None);
        }
        self.own.search = None;
        self.save()
    }

    /// Bringt einen Vorschlag auf den neuesten Stand, wenn er im Weg steht oder
    /// alt wird. Jedes weitere Mal lässt er sich mehr Zeit.
    fn freshen(&mut self, standing: &Standing, state: CiState) -> Result<(), String> {
        let urgent = matches!(standing.gate, Gate::Conflict | Gate::Behind)
            || (state == CiState::Failure && !self.own.stuck);
        let pause = DAY * i64::from(self.own.refreshes);
        let (since, wait) = match self.own.refreshed {
            Some(at) => (at, if urgent { pause } else { pause.max(STALE) }),
            None => (self.own.opened, if urgent { 0 } else { STALE }),
        };
        if self.now - since < wait {
            return Ok(());
        }
        let head = self.desk.head(&self.own.base).map_err(|e| e.to_string())?;
        let moved = head != self.own.made.start;
        if urgent && !moved {
            return Ok(());
        }
        // Auf einem roten Hauptzweig wäre auch der neue Stand rot.
        if moved && matches!(self.base_state(&head)?, CiState::Failure | CiState::Pending) {
            return Ok(());
        }
        self.own.refreshed = Some(self.now);
        // Vorher, damit ein Fehler nicht alle zehn Minuten wiederkommt.
        self.save()?;
        let built = self.yard.build(&Order {
            start: head.clone(),
            as_of: self.now,
            scope: without_shelved(&self.entry.shelved),
        })?;
        let Some(built) = built else {
            self.desk
                .close(self.own.number, OUTDATED)
                .map_err(|e| e.to_string())?;
            return gone(self.store, self.project, &self.own).map(|_| ());
        };
        if !moved && built.steps == self.own.made.steps {
            return Ok(());
        }
        self.own.refreshes = self.own.refreshes.saturating_add(1);
        self.own.made.start = head;
        self.own.made.as_of = self.now;
        self.replace(built, None)
    }

    /// Zeigt der CI einen Stand der Suche. Jeder kostet einen Lauf.
    fn show(&mut self, built: Built, search: Option<Search>) -> Result<(), String> {
        self.own.runs = self.own.runs.saturating_add(1);
        self.replace(built, search)
    }

    /// Tauscht den Stand des Vorschlags. Der neue ist schon vorher vermerkt,
    /// damit DEVwerft ihn auch nach einem Absturz als eigenen erkennt.
    fn replace(&mut self, built: Built, search: Option<Search>) -> Result<(), String> {
        let expected = self.own.sha.clone();
        let mut next = self.own.clone();
        next.sha = built.sha;
        next.size = built.size;
        next.made.steps = built.steps;
        next.opened = self.now;
        next.hold = Some(if search.is_some() {
            Hold::Searching
        } else {
            Hold::Fresh
        });
        if search.is_none() {
            next.rerun = None;
        }
        next.search = search;
        next.next = None;
        let noted = next.clone();
        self.change(|own| own.next = Some(Box::new(noted)))?;
        self.yard.replace(&next.branch, &expected, &next.sha)?;
        self.own = next;
        self.save()
    }

    /// Kam ein vermerkter Stand noch an?
    fn settle(&mut self, standing: &Standing) -> Result<(), String> {
        let Some(next) = self.own.next.take() else {
            return Ok(());
        };
        if standing.sha == next.sha {
            self.own = *next;
        } else if standing.sha != self.own.sha {
            return Ok(()); // Ein fremder Commit.
        }
        self.save()
    }

    fn shelve(&mut self, search: &Search) -> Result<(), String> {
        let (url, at) = (self.own.url.clone(), self.now);
        change(self.store, self.project, |entry| {
            for step in &search.culprits {
                entry.shelved.retain(|s| s.step.key() != step.key());
                entry.shelved.insert(
                    0,
                    Shelved {
                        step: step.clone(),
                        checks: search.checks.clone(),
                        url: url.clone(),
                        at,
                    },
                );
            }
            entry.shelved.truncate(MOST_SHELVED);
        })
    }

    fn save(&self) -> Result<(), String> {
        let own = self.own.clone();
        self.change(|kept| *kept = own)
    }

    /// Ändert den Vorschlag nur, wenn es noch derselbe ist.
    fn change(&self, work: impl FnOnce(&mut OwnProposal)) -> Result<(), String> {
        change(self.store, self.project, |entry| {
            if let Some(kept) = entry
                .pending
                .as_mut()
                .filter(|p| p.number == self.own.number)
            {
                work(kept);
            }
        })
    }
}

/// Was in `all` steckt, aber nicht in `known`. Eine andere Version zählt als
/// etwas anderes.
pub(super) fn missing(all: &[Step], known: &[Step]) -> Vec<Step> {
    all.iter().filter(|s| !known.contains(s)).cloned().collect()
}

fn red_names(checks: &[CiCheck]) -> Vec<String> {
    const SHOWN: usize = 3;
    checks
        .iter()
        .filter(|c| c.state == CiState::Failure)
        .take(SHOWN)
        .map(|c| c.name.clone())
        .collect()
}
