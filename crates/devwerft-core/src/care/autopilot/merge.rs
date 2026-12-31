//! Geprüfte Updates selbst zusammenführen (ADR-0124). Betrifft nur Vorschläge,
//! die der Autopilot selbst angelegt und deren Commit er sich gemerkt hat. Im
//! Zweifel bleibt der Vorschlag für den Menschen liegen, mit dem Grund.
//! Danach beobachtet er den Hauptzweig und bereitet bei Rot die Rücknahme vor.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::mend::{Made, Search};
use super::store::{AutopilotStore, ProjectAutopilot};
use crate::care::{LockScan, compatible, prerelease};
use crate::forge::{CiCheck, CiState, CiStatus, Forge, ForgeError, Gate, PullState, Standing};

const MINUTE: i64 = 60;
/// Erst danach zählt „grün“: Manche Prüfungen melden sich verspätet an.
const SETTLED: i64 = 10 * MINUTE;
/// So viel Zeit bekommt der Dienst, um eine Anfrage zu erledigen.
const ASKED_FOR: i64 = 30 * MINUTE;
/// So lange muss der Hauptzweig rot bleiben. Ein Neustart kann ihn heilen.
const RED_FOR: i64 = 10 * MINUTE;
/// Meldet sich auf dem Hauptzweig so lange keine Prüfung, gibt es dort keine.
const SILENT: i64 = 24 * 60 * MINUTE;
/// Länger als so lange wartet niemand auf ein Ergebnis.
const GIVE_UP: i64 = 7 * 24 * 60 * MINUTE;
/// So oft wird versucht, die Rücknahme anzulegen.
const TRIES: u8 = 3;

/// Wie weit ein Update springt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Size {
    Small,
    /// Auch indirekte Pakete zählen.
    Major {
        packages: Vec<String>,
    },
    /// Die Sperrdatei verrät es nicht.
    Unclear,
}

/// Vergleicht die festgeschriebenen Versionen vor und nach dem Update.
pub fn step_size(before: &LockScan, after: &LockScan, files: &[String]) -> Size {
    type Versions<'a> = BTreeMap<(&'a str, &'a str, &'a str), BTreeSet<&'a str>>;
    fn versions(scan: &LockScan) -> Versions<'_> {
        let mut all = Versions::new();
        for p in &scan.packages {
            all.entry((&p.file, &p.ecosystem, &p.name))
                .or_default()
                .insert(&p.version);
        }
        all
    }
    if after.unchecked.iter().any(|u| files.contains(&u.file)) {
        return Size::Unclear;
    }
    let (old, new) = (versions(before), versions(after));
    if old == new {
        return Size::Unclear;
    }
    let packages: BTreeSet<String> = new
        .iter()
        .filter(|(key, versions)| {
            old.get(*key).is_some_and(|known| {
                versions.difference(known).any(|v| {
                    prerelease(v) || !known.iter().any(|k| !prerelease(k) && compatible(k, v))
                })
            })
        })
        .map(|((_, _, name), _)| (*name).to_string())
        .collect();
    if packages.is_empty() {
        Size::Small
    } else {
        Size::Major {
            packages: packages.into_iter().collect(),
        }
    }
}

/// Warum ein Vorschlag gerade nicht zusammengeführt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hold {
    /// Gerade erst angelegt.
    Fresh,
    NoCi,
    CiRunning,
    CiRed,
    /// Der Zweig steht nicht mehr bei dem Commit von DEVwerft.
    Foreign,
    Major,
    Unclear,
    Draft,
    Conflict,
    Behind,
    /// Eine Regel des Repositories ist offen, meist eine Freigabe.
    Blocked,
    /// Der Hauptzweig ist schon vorher rot.
    BaseRed,
    /// Das vorige Update wird noch beobachtet.
    Previous,
    /// DEVwerft sucht das Paket, an dem die CI scheitert (ADR-0156).
    Searching,
    /// Der Dienst hat abgelehnt.
    Refused,
    /// Der Dienst kann nicht genau einen Stand zusammenführen.
    Unsupported,
}

/// Ein vom Autopiloten angelegter Vorschlag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnProposal {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub base: String,
    /// Der Commit, den DEVwerft übertragen hat.
    pub sha: String,
    pub size: Size,
    pub opened: i64,
    #[serde(default)]
    pub hold: Option<Hold>,
    /// Seit wann der Dienst zusammenführen soll. Steht vor der Anfrage fest,
    /// damit auch nach einem Absturz klar ist, wer es war.
    #[serde(default)]
    pub asked: Option<i64>,
    /// Ab hier: zerlegen und frisch halten (ADR-0156).
    #[serde(default)]
    pub made: Made,
    #[serde(default)]
    pub search: Option<Search>,
    /// CI-Läufe, die die Suche schon ausgelöst hat.
    #[serde(default)]
    pub runs: u8,
    /// Wann die roten Prüfungen neu gestartet wurden.
    #[serde(default)]
    pub rerun: Option<i64>,
    /// Die Suche endete ohne Ergebnis.
    #[serde(default)]
    pub stuck: bool,
    #[serde(default)]
    pub refreshed: Option<i64>,
    #[serde(default)]
    pub refreshes: u8,
    /// Vorher rührt die Suche ihn nicht an, weil etwas nicht klappte.
    #[serde(default)]
    pub rest_until: i64,
    /// Der Stand, der diesen gerade ablöst.
    #[serde(default)]
    pub next: Option<Box<OwnProposal>>,
}

impl OwnProposal {
    /// Steht dort etwas anderes, als DEVwerft übertragen hat?
    pub(super) fn is_foreign(&self, now: &Standing) -> bool {
        now.sha != self.sha || now.head != self.branch || now.base != self.base
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Outcome {
    /// Die Prüfungen auf dem Hauptzweig stehen noch aus.
    Watching,
    Fine,
    /// Auf dem Hauptzweig läuft keine CI.
    Unwatched,
    /// Der Hauptzweig wurde rot, die Rücknahme liegt als Vorschlag bereit.
    TakenBack {
        url: String,
    },
    /// Der Hauptzweig wurde rot, die Rücknahme ließ sich nicht anlegen.
    Red,
}

/// Ein selbst zusammengeführtes Update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merged {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub base: String,
    /// Der Commit auf dem Hauptzweig.
    pub commit: Option<String>,
    pub at: i64,
    pub outcome: Outcome,
    #[serde(default)]
    pub red_since: Option<i64>,
    #[serde(default)]
    pub tries: u8,
}

/// Der Hauptzweig wurde nach einem eigenen Zusammenführen rot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub merged: Merged,
}

/// Was der Ablauf vom Git-Dienst braucht.
pub trait Service {
    fn standing(&self, number: u64) -> Result<Standing, ForgeError>;
    fn merge(&self, number: u64, sha: &str) -> Result<(), ForgeError>;
    fn head(&self, branch: &str) -> Result<String, ForgeError>;
    fn checks(&self, sha: &str) -> Result<Vec<CiCheck>, ForgeError>;
}

/// Ein Repository bei einem Dienst.
impl Service for (&dyn Forge, &str) {
    fn standing(&self, number: u64) -> Result<Standing, ForgeError> {
        self.0.standing(self.1, number)
    }
    fn merge(&self, number: u64, sha: &str) -> Result<(), ForgeError> {
        self.0.merge_exactly(self.1, number, sha)
    }
    fn head(&self, branch: &str) -> Result<String, ForgeError> {
        self.0.branch_head(self.1, branch)
    }
    fn checks(&self, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        self.0.ci_checks(self.1, sha)
    }
}

/// `None`, wenn alles für das Zusammenführen spricht.
fn judge(
    service: &impl Service,
    own: &OwnProposal,
    now: Standing,
    time: i64,
) -> Result<Option<Hold>, ForgeError> {
    if own.is_foreign(&now) {
        return Ok(Some(Hold::Foreign));
    }
    match own.size {
        Size::Small => {}
        Size::Major { .. } => return Ok(Some(Hold::Major)),
        Size::Unclear => return Ok(Some(Hold::Unclear)),
    }
    if now.draft {
        return Ok(Some(Hold::Draft));
    }
    let checks = service.checks(&own.sha)?;
    match CiStatus::from_checks(&checks).state {
        CiState::Failure => return Ok(Some(Hold::CiRed)),
        CiState::Pending => return Ok(Some(Hold::CiRunning)),
        _ if time - own.opened < SETTLED => return Ok(Some(Hold::Fresh)),
        CiState::None => return Ok(Some(Hold::NoCi)),
        // Lauter übersprungene Prüfungen haben nichts geprüft.
        CiState::Success if checks.iter().all(|c| c.skipped) => return Ok(Some(Hold::NoCi)),
        CiState::Success => {}
    }
    // War der Hauptzweig vorher schon rot, sagt er danach nichts mehr aus.
    match state_of(service, &service.head(&own.base)?)? {
        CiState::Failure => return Ok(Some(Hold::BaseRed)),
        CiState::Pending => return Ok(Some(Hold::CiRunning)),
        _ => {}
    }
    Ok(match now.gate {
        Gate::Free => None,
        Gate::Waiting => Some(Hold::CiRunning),
        Gate::Conflict => Some(Hold::Conflict),
        Gate::Behind => Some(Hold::Behind),
        Gate::Blocked => Some(Hold::Blocked),
    })
}

pub(super) fn state_of(service: &impl Service, sha: &str) -> Result<CiState, ForgeError> {
    Ok(CiStatus::from_checks(&service.checks(sha)?).state)
}

/// Netzstörungen und Ratenlimits gehen von selbst vorbei.
pub fn retry(err: &ForgeError) -> bool {
    matches!(err, ForgeError::Network(_) | ForgeError::RateLimited { .. })
        || matches!(err, ForgeError::Api { status, .. } if *status >= 500)
}

/// Sieht zwischen zwei Läufen nach: erst dem Hauptzweig nach dem letzten
/// Zusammenführen, dann dem offenen Vorschlag. `take_back` legt die Rücknahme
/// als Vorschlag an und gibt dessen Adresse zurück.
pub fn tend(
    store: &AutopilotStore,
    project: &str,
    service: &impl Service,
    now: i64,
    take_back: impl FnOnce(&Merged) -> Result<String, String>,
) -> Result<Option<Event>, String> {
    let entry = load(store, project)?;
    if let Some(merged) = entry.watching() {
        let event = watch(store, project, service, merged, now, take_back)?;
        if event.is_some() {
            return Ok(event);
        }
    }
    let entry = load(store, project)?;
    let Some(own) = entry.to_tend() else {
        return Ok(None);
    };
    let standing = match service.standing(own.number) {
        Err(ForgeError::Unsupported(_)) => return hold(store, project, own, Hold::Unsupported),
        Err(ForgeError::NotFound) => return gone(store, project, own),
        other => other.map_err(|e| e.to_string())?,
    };
    match standing.state {
        PullState::Merged if own.asked.is_some() => {
            return landed(store, project, own, standing.landed, now);
        }
        // Ein Mensch war schneller.
        PullState::Merged | PullState::Closed => return gone(store, project, own),
        PullState::Open if own.asked.is_some_and(|at| now - at < ASKED_FOR) => return Ok(None),
        PullState::Open => {}
    }
    if !entry.settings.merges() {
        // Ausgeschaltet, und der Dienst hat die Anfrage nicht mehr erledigt.
        change(store, project, |entry| {
            if let Some(pending) = entry.pending.as_mut() {
                pending.asked = None;
            }
        })?;
        return Ok(None);
    }
    if entry.watching().is_some() {
        return hold(store, project, own, Hold::Previous);
    }
    // Ein Zwischenstand der Suche ist nicht zum Behalten gedacht.
    if entry.settings.mends() && (own.search.is_some() || own.next.is_some()) {
        return hold(store, project, own, Hold::Searching);
    }
    if let Some(reason) = judge(service, own, standing, now).map_err(|e| e.to_string())? {
        return hold(store, project, own, reason);
    }

    // Der Schalter kann während der Abfragen umgelegt worden sein.
    let go = change(store, project, |entry| {
        let on = entry.settings.merges();
        match entry.pending.as_mut().filter(|p| p.number == own.number) {
            Some(pending) if on => {
                pending.asked = Some(now);
                pending.hold = None;
                true
            }
            _ => false,
        }
    })?;
    if !go {
        return Ok(None);
    }
    match service.merge(own.number, &own.sha) {
        Ok(()) => {}
        // Ob es geklappt hat, zeigt der nächste Blick.
        Err(err) if retry(&err) => return Err(err.to_string()),
        Err(_) => return hold(store, project, own, Hold::Refused),
    }
    // Manche Dienste brauchen einen Moment, dann ist es beim nächsten Mal so weit.
    match service.standing(own.number) {
        Ok(after) if after.state == PullState::Merged => {
            landed(store, project, own, after.landed, now)
        }
        _ => Ok(None),
    }
}

pub(super) fn load(store: &AutopilotStore, project: &str) -> Result<ProjectAutopilot, String> {
    let mut state = store.load().map_err(|e| e.to_string())?;
    Ok(state.projects.remove(project).unwrap_or_default())
}

pub(super) fn change<T>(
    store: &AutopilotStore,
    project: &str,
    work: impl FnOnce(&mut ProjectAutopilot) -> T,
) -> Result<T, String> {
    store
        .update(|state| work(state.projects.entry(project.to_string()).or_default()))
        .map_err(|e| e.to_string())
}

/// Hier ist keine Anfrage mehr offen: Was danach geschieht, war nicht DEVwerft.
fn hold(
    store: &AutopilotStore,
    project: &str,
    own: &OwnProposal,
    reason: Hold,
) -> Result<Option<Event>, String> {
    if own.hold != Some(reason) || own.asked.is_some() || reason == Hold::Refused {
        change(store, project, |entry| {
            if let Some(pending) = entry.pending.as_mut().filter(|p| p.number == own.number) {
                pending.hold = Some(reason);
                pending.asked = None;
            }
        })?;
    }
    Ok(None)
}

pub(super) fn gone(
    store: &AutopilotStore,
    project: &str,
    own: &OwnProposal,
) -> Result<Option<Event>, String> {
    change(store, project, |entry| {
        entry.pending.take_if(|p| p.number == own.number);
    })?;
    Ok(None)
}

fn landed(
    store: &AutopilotStore,
    project: &str,
    own: &OwnProposal,
    commit: Option<String>,
    now: i64,
) -> Result<Option<Event>, String> {
    let merged = Merged {
        number: own.number,
        title: own.title.clone(),
        url: own.url.clone(),
        base: own.base.clone(),
        outcome: match commit {
            Some(_) => Outcome::Watching,
            None => Outcome::Unwatched,
        },
        commit,
        at: now,
        red_since: None,
        tries: 0,
    };
    change(store, project, |entry| entry.landed(merged))?;
    Ok(None)
}

enum Main {
    Waiting,
    Fine,
    Unwatched,
    Red,
}

/// Rot zählt nur, wenn auch der neueste Stand des Hauptzweigs rot ist. Sonst
/// hat es schon jemand behoben, oder ein neuer Commit hat den Lauf abgebrochen.
fn look_at_main(service: &impl Service, merged: &Merged, now: i64) -> Result<Main, ForgeError> {
    let Some(commit) = &merged.commit else {
        return Ok(Main::Unwatched);
    };
    let age = now - merged.at;
    let patient = |limit| {
        if age > limit {
            Main::Unwatched
        } else {
            Main::Waiting
        }
    };
    Ok(match state_of(service, commit)? {
        CiState::Success => Main::Fine,
        CiState::None => patient(SILENT),
        CiState::Pending => patient(GIVE_UP),
        CiState::Failure => {
            let head = service.head(&merged.base)?;
            if head == *commit {
                return Ok(Main::Red);
            }
            match state_of(service, &head)? {
                CiState::Failure => Main::Red,
                CiState::Success => Main::Fine,
                _ => patient(GIVE_UP),
            }
        }
    })
}

fn watch(
    store: &AutopilotStore,
    project: &str,
    service: &impl Service,
    merged: &Merged,
    now: i64,
    take_back: impl FnOnce(&Merged) -> Result<String, String>,
) -> Result<Option<Event>, String> {
    let mut next = merged.clone();
    match look_at_main(service, merged, now).map_err(|e| e.to_string())? {
        Main::Waiting => next.red_since = None,
        Main::Fine => next.outcome = Outcome::Fine,
        Main::Unwatched => next.outcome = Outcome::Unwatched,
        Main::Red => {
            let since = *next.red_since.get_or_insert(now);
            if now - since >= RED_FOR {
                next.tries += 1;
                match take_back(merged) {
                    Ok(url) => next.outcome = Outcome::TakenBack { url },
                    Err(err) => {
                        crate::diagnostics::fault("Rücknahme nicht angelegt", err);
                        if next.tries >= TRIES {
                            next.outcome = Outcome::Red;
                        }
                    }
                }
            }
        }
    }
    if next == *merged {
        return Ok(None);
    }
    let bad = matches!(next.outcome, Outcome::TakenBack { .. } | Outcome::Red);
    change(store, project, |entry| {
        if let Some(kept) = entry
            .merged
            .iter_mut()
            .find(|m| m.number == next.number && m.at == next.at)
        {
            *kept = next.clone();
        }
        // Sonst käme dasselbe Update beim nächsten Lauf gleich wieder.
        if bad {
            entry.settings.merge_updates = false;
        }
    })?;
    Ok(bad.then_some(Event { merged: next }))
}
