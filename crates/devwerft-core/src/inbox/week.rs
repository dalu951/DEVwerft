//! Wochenüberblick (ADR-0147): was in der vorigen Woche in allen Projekten lief
//! und was es gekostet hat. Er entsteht ohne Agent aus dem, was die Bereiche
//! ohnehin festhalten. Die Oberfläche macht aus den Zahlen Sätze.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::automation::{Automation, Cause, RUNS_KEPT, RunStatus};
use crate::care::autopilot::{AutopilotState, HISTORY};
use crate::history::{Item, PRODUCT_RUN, SessionStatus, Summary, UsageSummary, UsageTotals};
use crate::journey::{Journey, LogKind, MAX_LOG};
use crate::lead::{Board, State};
use crate::project::belongs_to;
use crate::publish::{Publication, RELEASES_KEPT};

/// Ließ sich etwas nicht lesen, folgt nach dieser Zeit ein neuer Versuch.
const RETRY: i64 = 60 * 60;

/// Eine abgeschlossene Woche, von Montag bis Sonntag nach der Uhr an der Wand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// Daran ist die Woche zu erkennen, auch nach einer Reise in eine andere Zeitzone.
    pub monday: NaiveDate,
    pub from: i64,
    /// Der Montag danach, er zählt nicht mehr mit.
    pub until: i64,
}

impl Span {
    /// Die letzte volle Woche vor `now`.
    pub fn before<Z: TimeZone>(now: &DateTime<Z>) -> Self {
        let today = now.date_naive();
        let next = today - Days::new(u64::from(today.weekday().num_days_from_monday()));
        let monday = next - Days::new(7);
        Self {
            monday,
            from: midnight(&now.timezone(), monday),
            until: midnight(&now.timezone(), next),
        }
    }

    pub fn last() -> Self {
        Self::before(&Local::now())
    }

    fn holds(&self, at: i64) -> bool {
        (self.from..self.until).contains(&at)
    }
}

/// Wo die Uhr um Mitternacht vorgestellt wird, beginnt der Tag später.
fn midnight<Z: TimeZone>(zone: &Z, day: NaiveDate) -> i64 {
    (0..24)
        .filter_map(|hour| day.and_hms_opt(hour, 0, 0))
        .find_map(|time| zone.from_local_datetime(&time).earliest())
        .map_or_else(
            || day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp(),
            |time| time.timestamp(),
        )
}

/// Was gezählt wird. Zu jedem gibt es einen Bereich, in dem es nachzulesen ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    /// „Mein Produkt“: Eine Fassung wurde fertig.
    Ready,
    /// Ein Schritt am Produkt ist geschafft.
    Step,
    /// Veröffentlichte Fassungen.
    Release,
    /// Die Pflege hat Bausteine des Produkts erneuert.
    Renewal,
    /// Begonnene Sitzungen.
    Session,
    /// Begonnene Feature-Abläufe.
    Flow,
    /// Übernommene Pins der Projektleitung.
    Pin,
    Automation,
    /// Läufe des Autopiloten.
    Care,
    /// Neue Vorschläge des Autopiloten.
    Proposal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Figure {
    pub what: What,
    pub count: u32,
    /// Davon gescheitert.
    pub failed: u32,
    /// Älteres ist schon weggefallen: Es waren mindestens so viele.
    pub at_least: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectWeek {
    pub project: PathBuf,
    pub name: String,
    pub figures: Vec<Figure>,
    pub usage: UsageTotals,
}

/// Bereiche, die ihren Teil beitragen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Usage,
    History,
    Products,
    Releases,
    Lead,
    Automations,
    Care,
}

/// Der Stand aller Bereiche. `None`: gerade nicht lesbar.
#[derive(Default)]
pub struct Sources {
    /// Nur der Verbrauch der betrachteten Woche.
    pub usage: Option<UsageSummary>,
    /// Bis zum Ende dieser Woche hat schon einmal ein Agent gearbeitet.
    pub known: bool,
    pub history: Option<Vec<Item>>,
    pub products: Option<Vec<Journey>>,
    pub releases: Option<Vec<Publication>>,
    pub lead: Option<Vec<Board>>,
    pub automations: Option<Vec<Automation>>,
    pub care: Option<AutopilotState>,
}

/// Einmal gebaut, bleibt der Überblick die Woche über gleich, auch wenn die
/// Bereiche ältere Einträge inzwischen wegräumen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Week {
    pub span: Span,
    /// Projekte, in denen etwas lief, das regste zuerst.
    pub projects: Vec<ProjectWeek>,
    /// Alles zusammen, auch aus Projekten, die nicht in der Liste stehen.
    pub usage: UsageTotals,
    /// Ohne sie ist der Überblick unvollständig.
    pub unread: Vec<Source>,
    known: bool,
    made: i64,
}

impl Week {
    pub fn new(span: Span, sources: &Sources, projects: &[(PathBuf, String)], now: i64) -> Self {
        let mut unread = Vec::new();
        let mut missing = |absent: bool, source| {
            if absent {
                unread.push(source);
            }
        };
        missing(sources.usage.is_none(), Source::Usage);
        missing(sources.history.is_none(), Source::History);
        missing(sources.products.is_none(), Source::Products);
        missing(sources.releases.is_none(), Source::Releases);
        missing(sources.lead.is_none(), Source::Lead);
        missing(sources.automations.is_none(), Source::Automations);
        missing(sources.care.is_none(), Source::Care);

        let mut rows: Vec<ProjectWeek> = projects
            .iter()
            .map(|(path, name)| ProjectWeek {
                project: path.clone(),
                name: name.clone(),
                figures: Vec::new(),
                usage: UsageTotals::default(),
            })
            .collect();
        count(&span, sources, &mut |project, what, tally| {
            if let Some(i) = home(projects, project) {
                rows[i].add(what, tally);
            }
        });
        for group in sources.usage.iter().flat_map(|u| &u.by_project) {
            let place = group.key.as_deref().map(Path::new);
            if let Some(i) = place.and_then(|path| home(projects, path)) {
                rows[i].usage.join(&group.totals);
            }
        }
        rows.retain(|row| !row.figures.is_empty() || row.usage.runs > 0);
        for row in &mut rows {
            row.figures.sort_by_key(|f| f.what);
        }
        let weight = |row: &ProjectWeek| {
            let done: u32 = row.figures.iter().map(|f| f.count).sum();
            (row.usage.runs, done)
        };
        rows.sort_by(|a, b| weight(b).cmp(&weight(a)).then_with(|| a.name.cmp(&b.name)));
        Self {
            span,
            projects: rows,
            usage: sources
                .usage
                .as_ref()
                .map(|u| u.total.clone())
                .unwrap_or_default(),
            unread,
            known: sources.known,
            made: now,
        }
    }

    /// Gehört er zu einer anderen Woche oder fehlte beim letzten Mal etwas?
    pub fn stale(&self, span: &Span, now: i64) -> bool {
        self.span.monday != span.monday
            || (!self.unread.is_empty() && !(0..RETRY).contains(&(now - self.made)))
    }

    /// Wer DEVwerft gerade erst kennenlernt, hatte keine ruhige Woche, sondern keine.
    pub fn worth_showing(&self) -> bool {
        self.known || !self.projects.is_empty() || !self.unread.is_empty()
    }

    /// Wer ein Projekt umbenennt oder entfernt, soll das auch hier sehen.
    pub(super) fn refit(&mut self, projects: &[(PathBuf, String)]) {
        self.projects.retain_mut(|row| {
            let found = projects.iter().find(|(path, _)| *path == row.project);
            if let Some((_, name)) = found {
                row.name.clone_from(name);
            }
            found.is_some()
        });
    }
}

/// Das Projekt der Liste, zu dem ein Ordner gehört. Bei verschachtelten das innere.
pub fn home(projects: &[(PathBuf, String)], path: &Path) -> Option<usize> {
    projects
        .iter()
        .position(|(root, _)| root == path)
        .or_else(|| {
            (0..projects.len())
                .filter(|i| belongs_to(&projects[*i].0, path))
                .max_by_key(|i| projects[*i].0.components().count())
        })
}

#[derive(Default)]
struct Tally {
    count: usize,
    failed: usize,
    at_least: bool,
}

impl ProjectWeek {
    fn add(&mut self, what: What, tally: Tally) {
        if tally.count == 0 {
            return;
        }
        let number = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let i = match self.figures.iter().position(|f| f.what == what) {
            Some(i) => i,
            None => {
                self.figures.push(Figure {
                    what,
                    count: 0,
                    failed: 0,
                    at_least: false,
                });
                self.figures.len() - 1
            }
        };
        let figure = &mut self.figures[i];
        figure.count += number(tally.count);
        figure.failed += number(tally.failed);
        figure.at_least |= tally.at_least;
    }
}

/// Zählt Einträge einer Liste, die nur die neuesten `kept` aufhebt, neueste zuerst.
fn capped<T>(
    list: &[T],
    kept: usize,
    span: &Span,
    at: impl Fn(&T) -> i64,
    hit: impl Fn(&T) -> bool,
) -> Tally {
    Tally {
        count: list.iter().filter(|x| span.holds(at(x)) && hit(x)).count(),
        failed: 0,
        at_least: list.len() >= kept && list.last().is_some_and(|x| at(x) > span.from),
    }
}

fn count(span: &Span, sources: &Sources, add: &mut impl FnMut(&Path, What, Tally)) {
    for item in sources.history.iter().flatten() {
        let (project, what, started, status) = match &item.summary {
            Summary::Session(s) => (&s.project, What::Session, s.started_at, s.status),
            // Zählt schon als Schritt am Produkt.
            Summary::Flow(f) if f.id.starts_with(PRODUCT_RUN) => continue,
            Summary::Flow(f) => (&f.project, What::Flow, f.started_at, f.status),
        };
        if span.holds(started) {
            let failed = usize::from(status == SessionStatus::Failed);
            let one = Tally {
                count: 1,
                failed,
                at_least: false,
            };
            add(project, what, one);
        }
    }
    for journey in sources.products.iter().flatten() {
        for (what, kind) in [
            (What::Ready, LogKind::Finished),
            (What::Step, LogKind::TaskDone),
            (What::Renewal, LogKind::CareUpdated),
        ] {
            let tally = capped(&journey.log, MAX_LOG, span, |e| e.at, |e| e.kind == kind);
            add(&journey.project, what, tally);
        }
    }
    for site in sources.releases.iter().flatten() {
        let tally = capped(&site.releases, RELEASES_KEPT, span, |r| r.at, |_| true);
        add(&site.project, What::Release, tally);
    }
    for board in sources.lead.iter().flatten() {
        let done = |t: &&crate::lead::Thread| {
            t.state == State::Done && t.ended.is_some_and(|at| span.holds(at))
        };
        let tally = Tally {
            count: board.threads.iter().filter(done).count(),
            ..Tally::default()
        };
        add(&board.project, What::Pin, tally);
    }
    for automation in sources.automations.iter().flatten() {
        // Ein Probelauf ist keine Automation, die lief, und vertagt zählt erst die Wiederholung.
        let real = |r: &crate::automation::Run| {
            r.cause != Cause::Trial && r.status != RunStatus::Postponed
        };
        let failed = |r: &crate::automation::Run| real(r) && r.status == RunStatus::Failed;
        let mut tally = capped(&automation.runs, RUNS_KEPT, span, |r| r.started, real);
        tally.failed = capped(&automation.runs, RUNS_KEPT, span, |r| r.started, failed).count;
        add(&automation.draft.project, What::Automation, tally);
    }
    for (project, care) in sources.care.iter().flat_map(|c| &c.projects) {
        let fresh = |r: &crate::care::autopilot::RunReport| {
            r.proposal.as_ref().is_some_and(|p| !p.existing)
        };
        let project = Path::new(project);
        let runs = capped(&care.history, HISTORY, span, |r| r.started, |_| true);
        add(project, What::Care, runs);
        let proposals = capped(&care.history, HISTORY, span, |r| r.started, fresh);
        add(project, What::Proposal, proposals);
    }
}
