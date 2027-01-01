//! Macht aus dem Stand der einzelnen Bereiche Einträge für den Posteingang.

use std::collections::HashSet;
use std::path::Path;

use super::{Ask, Item, Kind, Place, Reason};
use crate::automation::suggest::Suggestion;
use crate::automation::{Automation, Cause, Run, RunStatus};
use crate::care::health::{self, Tidy};
use crate::foreign::{Source, clean_line};
use crate::harness::{SessionEvent, shorten};
use crate::history::{BudgetScope, BudgetStop};
use crate::journey::{Journey, MendReport, Need};
use crate::logins::Barred;
use crate::publish::shield::Standing;
use crate::review::Review;
use crate::talks::{Round, Stage};
use crate::upgrade::{CLOSED, Ending, Upgrade};
use crate::uptime::{Report, Trouble};

/// Länge von Titel und Einzelheit in der Liste.
const SUBJECT: usize = 140;
const DETAIL: usize = 400;

fn item(id: String, kind: Kind, reason: Reason, place: Place, at: i64) -> Item {
    Item {
        id,
        kind,
        reason,
        project: None,
        project_name: String::new(),
        subject: String::new(),
        detail: String::new(),
        at,
        place,
        record: None,
        ask: None,
    }
}

/// Eine Sitzung oder ein Ablauf, wie der Posteingang sie braucht.
#[derive(Debug, Clone, Copy)]
pub struct Job<'a> {
    /// Nummer des laufenden Auftrags.
    pub id: u64,
    pub project: &'a Path,
    pub task: &'a str,
    pub place: Place,
    pub record: Option<&'a str>,
}

impl Job<'_> {
    fn item(&self, id: String, kind: Kind, reason: Reason, at: i64) -> Item {
        Item {
            project: Some(self.project.to_path_buf()),
            subject: first_line(self.task, SUBJECT),
            record: self.record.map(str::to_string),
            ..item(id, kind, reason, self.place, at)
        }
    }

    /// Kennung des Ergebnisses. Eine fortgesetzte Sitzung behält sie.
    pub fn done_id(&self) -> String {
        match self.record {
            Some(record) => format!("done:{record}"),
            None => format!("done:{}", self.id),
        }
    }

    /// Eine offene Frage oder Freigabe, sonst `None`.
    pub fn asks(&self, event: &SessionEvent, at: i64) -> Option<Item> {
        let (request_id, kind, reason) = match event {
            SessionEvent::Question { request_id, .. } => {
                (request_id, Kind::Question, Reason::AgentAsks)
            }
            SessionEvent::Approval { request_id, .. } => {
                (request_id, Kind::Approval, Reason::AgentWantsPermission)
            }
            _ => return None,
        };
        Some(Item {
            ask: Some(Ask {
                session: self.id,
                request: event.clone(),
            }),
            ..self.item(format!("ask:{}:{request_id}", self.id), kind, reason, at)
        })
    }

    /// Der Agent kommt gerade nicht weiter, die Arbeit lässt sich fortsetzen.
    pub fn limited(&self, summary: &str, at: i64) -> Item {
        Item {
            detail: shorten(summary.trim(), DETAIL),
            ..self.item(self.done_id(), Kind::Done, Reason::LimitReached, at)
        }
    }

    /// Die App endete vorher. Beantworten lässt sich eine offene Frage nicht mehr,
    /// der Mensch kann aber weitermachen lassen (ADR-0099).
    pub fn cut_off(&self, asked: Option<&SessionEvent>, at: i64) -> Item {
        let (reason, detail) = match asked {
            None => (Reason::CutOff, String::new()),
            Some(event) => (Reason::Unanswered, wording(event)),
        };
        Item {
            detail: shorten(detail.trim(), DETAIL),
            ..self.item(self.done_id(), Kind::Done, reason, at)
        }
    }

    pub fn done(&self, success: bool, summary: &str, at: i64) -> Item {
        let reason = if success {
            Reason::Finished
        } else {
            Reason::Failed
        };
        Item {
            detail: shorten(summary.trim(), DETAIL),
            ..self.item(self.done_id(), Kind::Done, reason, at)
        }
    }
}

/// Worum es in einer Frage oder Freigabe ging.
fn wording(event: &SessionEvent) -> String {
    match event {
        SessionEvent::Question { questions, .. } => {
            let texts: Vec<&str> = questions.iter().map(|q| q.question.as_str()).collect();
            texts.join(" ")
        }
        SessionEvent::Approval { tool, detail, .. } if detail.trim().is_empty() => tool.clone(),
        SessionEvent::Approval { detail, .. } => detail.clone(),
        _ => String::new(),
    }
}

fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    shorten(line.trim(), max)
}

/// „Mein Produkt“ braucht den Menschen.
pub fn journey(journey: &Journey) -> Option<Item> {
    let need = journey.needs()?;
    let (kind, reason, name, detail) = match need {
        Need::Confirm => (Kind::Approval, Reason::Confirm, "confirm", String::new()),
        Need::Stuck { tasks } => (
            Kind::Question,
            Reason::Stuck,
            "stuck",
            tasks
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Need::Agent { message } => (Kind::Question, Reason::Agent, "agent", message.clone()),
        Need::Budget { message } if *message == BudgetStop::Damaged.to_string() => {
            (Kind::Question, Reason::Damaged, "damaged", message.clone())
        }
        Need::Budget { message } => (Kind::Question, Reason::Budget, "budget", message.clone()),
        Need::Trust { message } => (Kind::Approval, Reason::Trust, "trust", message.clone()),
        Need::Secrets { files } => (Kind::Question, Reason::Secrets, "secrets", files.join(", ")),
        Need::Keys { services } => (Kind::Question, Reason::Keys, "keys", services.join(", ")),
        Need::Overslept => (
            Kind::Question,
            Reason::Overslept,
            "overslept",
            String::new(),
        ),
        Need::Problem { message } => (Kind::Question, Reason::Problem, "problem", message.clone()),
    };
    // Der letzte Eintrag im Protokoll unterscheidet ein neues Mal vom alten.
    let since = journey.log.first().map_or(journey.created, |e| e.at);
    Some(Item {
        project: Some(journey.project.clone()),
        subject: shorten(&journey.name, SUBJECT),
        detail: shorten(&detail, DETAIL),
        ..item(
            format!("journey:{}:{name}:{since}", journey.project.display()),
            kind,
            reason,
            Place::Product,
            since,
        )
    })
}

/// „Mein Produkt“ ist fertig.
pub fn product_ready(journey: &Journey, at: i64) -> Item {
    Item {
        project: Some(journey.project.clone()),
        subject: shorten(&journey.name, SUBJECT),
        ..item(
            format!("done:product:{}", journey.project.display()),
            Kind::Done,
            Reason::ProductReady,
            Place::Product,
            at,
        )
    }
}

/// Kennung für das Ergebnis beim Einrichten eines lokalen Modells.
pub fn local_model_id(model: &str) -> String {
    format!("done:model:{model}")
}

/// Ein lokales Modell ist geladen und geprüft, oder `problem` sagt, warum nicht.
pub fn local_model(model: &str, name: &str, problem: Option<&str>, at: i64) -> Item {
    let reason = match problem {
        None => Reason::ModelReady,
        Some(_) => Reason::ModelFailed,
    };
    Item {
        subject: shorten(name, SUBJECT),
        detail: shorten(problem.unwrap_or_default(), DETAIL),
        ..item(local_model_id(model), Kind::Done, reason, Place::Models, at)
    }
}

/// Ein Vorschlag aus Wiederholungen (ADR-0159). Beantwortet wird er dort, wo
/// auch das ausgefüllte Formular steht.
pub fn suggestion(found: &Suggestion) -> Item {
    Item {
        project: Some(found.project.clone()),
        subject: first_line(&found.task, SUBJECT),
        ..item(
            format!("tip:automation:{}", found.id),
            Kind::Tip,
            Reason::Repeated,
            Place::Automation,
            found.at,
        )
    }
}

/// Ergebnis einer Automation (ADR-0077). Was regelmäßig kommt, ersetzt das
/// vorige, jedes andere Ereignis dagegen für sich. Was der Mensch selbst anhielt, weiß er,
/// und was nach einer Nutzungsgrenze neu beginnt, ist noch nicht fertig.
pub fn automation(automation: &Automation, run: &Run) -> Option<Item> {
    let reason = match run.status {
        RunStatus::Done => Reason::Finished,
        RunStatus::Failed => Reason::Failed,
        RunStatus::Interrupted => Reason::Interrupted,
        RunStatus::Running | RunStatus::Cancelled | RunStatus::Postponed => return None,
    };
    let id = match run.cause {
        Cause::Schedule | Cause::Care | Cause::After | Cause::Trial => &automation.id,
        Cause::Issue
        | Cause::Comment
        | Cause::Ci
        | Cause::Merged
        | Cause::Release
        | Cause::Product => &run.id,
    };
    Some(Item {
        project: Some(automation.draft.project.clone()),
        subject: shorten(&automation.draft.name, SUBJECT),
        detail: shorten(run.outcome.report.trim(), DETAIL),
        record: Some(automation.id.clone()),
        ..item(
            format!("done:automation:{id}"),
            Kind::Done,
            reason,
            Place::Automation,
            run.finished.unwrap_or(run.started),
        )
    })
}

pub fn upgrade_id(id: u64) -> String {
    format!("done:upgrade:{id}")
}

/// Ergebnis einer Umstellung auf eine neue Hauptversion (ADR-0091).
pub fn upgrade(upgrade: &Upgrade) -> Option<Item> {
    let (reason, detail) = match upgrade.state.ending.as_ref()? {
        Ending::Done => (Reason::Finished, ""),
        Ending::Stopped { reason, .. } if upgrade.state.resumable && reason == CLOSED => {
            (Reason::CutOff, "")
        }
        Ending::Stopped { reason, .. } => (Reason::Failed, reason.as_str()),
        // Wer selbst anhielt, weiß es.
        Ending::Cancelled => return None,
    };
    Some(Item {
        project: Some(upgrade.project.clone()),
        subject: shorten(&upgrade.jump.title(), SUBJECT),
        detail: shorten(detail, DETAIL),
        record: Some(upgrade.id.to_string()),
        ..item(
            upgrade_id(upgrade.id),
            Kind::Done,
            reason,
            Place::Upgrade,
            upgrade.finished.unwrap_or(upgrade.started),
        )
    })
}

pub fn health_id(project: &Path) -> String {
    format!("done:health:{}", project.display())
}

/// Ein Aufräumvorschlag liegt bereit (ADR-0161). Verworfenes stört niemanden:
/// Es ändert nichts und niemand muss etwas tun.
pub fn health(project: &Path, tidy: &Tidy) -> Option<Item> {
    use health::Ending::{Proposed, Ready};
    matches!(tidy.ending, Some(Proposed { .. } | Ready)).then(|| Item {
        project: Some(project.to_path_buf()),
        subject: shorten(&tidy.subject(), SUBJECT),
        ..item(
            health_id(project),
            Kind::Done,
            Reason::TidyReady,
            Place::Health,
            tidy.finished.unwrap_or(tidy.started),
        )
    })
}

pub fn lead_id(project: &Path) -> String {
    format!("done:lead:{}", project.display())
}

/// In einer Projektleitung läuft nichts mehr (ADR-0110). `failed` sagt, was sie
/// aufhält, sonst ist `reply` ihre letzte Antwort.
pub fn lead(project: &Path, reply: &str, failed: Option<&str>, at: i64) -> Item {
    let reason = if failed.is_some() {
        Reason::Failed
    } else {
        Reason::Finished
    };
    Item {
        project: Some(project.to_path_buf()),
        subject: first_line(reply, SUBJECT),
        detail: shorten(failed.unwrap_or_default(), DETAIL),
        ..item(lead_id(project), Kind::Done, reason, Place::Lead, at)
    }
}

/// Rote CI für einen Commit. `note` sagt, warum nicht repariert wurde oder was
/// die Reparatur ergab.
pub fn red_ci(
    project: &Path,
    branch: Option<&str>,
    sha: &str,
    checks: &[&str],
    note: Option<&str>,
    at: i64,
) -> Item {
    let mut subject = checks.join(", ");
    if let Some(branch) = branch {
        subject = format!("{branch}: {subject}");
    }
    Item {
        project: Some(project.to_path_buf()),
        subject: shorten(&subject, SUBJECT),
        detail: shorten(note.unwrap_or_default(), DETAIL),
        ..item(
            format!("ci:{}:{sha}", project.display()),
            Kind::Ci,
            Reason::CiRed,
            Place::Ci,
            at,
        )
    }
}

/// Geprüfte Pull Requests, deren Ergebnis noch nicht beim Dienst ist. `open`
/// sind die offenen Nummern, soweit bekannt: Was geschlossen wurde, wartet nicht.
pub fn reviews(project: &Path, reviews: &[Review], open: Option<&HashSet<u64>>) -> Vec<Item> {
    let mut newest: Vec<&Review> = Vec::new();
    for review in reviews {
        match newest.iter_mut().find(|r| r.number == review.number) {
            Some(known) if known.reviewed_at < review.reviewed_at => *known = review,
            Some(_) => {}
            None => newest.push(review),
        }
    }
    newest
        .into_iter()
        .filter(|r| !r.posted && open.is_none_or(|open| open.contains(&r.number)))
        .map(|r| Item {
            project: Some(project.to_path_buf()),
            subject: shorten(
                &format!(
                    "#{} {}",
                    r.number,
                    clean_line(Source::PullRequest, &r.title).text
                ),
                SUBJECT,
            ),
            detail: shorten(&r.summary, DETAIL),
            ..item(
                format!("review:{}:{}:{}", project.display(), r.number, r.head_sha),
                Kind::Review,
                Reason::ReviewReady,
                Place::Reviews,
                r.reviewed_at,
            )
        })
        .collect()
}

/// Abgearbeitete Kommentare, deren Antworten auf Freigabe warten. `open` wie bei
/// [`reviews`].
pub fn talks(project: &Path, rounds: &[Round], open: Option<&HashSet<u64>>) -> Vec<Item> {
    rounds
        .iter()
        .filter(|r| r.stage == Stage::Ready)
        .filter(|r| open.is_none_or(|open| open.contains(&r.number)))
        .map(|r| Item {
            project: Some(project.to_path_buf()),
            subject: shorten(
                &format!(
                    "#{} {}",
                    r.number,
                    clean_line(Source::PullRequest, &r.title).text
                ),
                SUBJECT,
            ),
            detail: shorten(&r.summary, DETAIL),
            ..item(
                format!("talks:{}:{}:{}", project.display(), r.number, r.at),
                Kind::Review,
                Reason::RepliesReady,
                Place::Reviews,
                r.at,
            )
        })
        .collect()
}

/// Ein veröffentlichtes Produkt hat eine Störung. `host` ist seine Adresse.
pub fn live(project: &Path, host: &str, trouble: &Trouble, at: i64) -> Item {
    let (reason, name, mark) = match trouble {
        Trouble::Down { since, .. } => (Reason::SiteDown, "down", *since),
        Trouble::Elsewhere { since, .. } => (Reason::SiteElsewhere, "elsewhere", *since),
        Trouble::Untrusted { since, .. } => (Reason::CertificateInvalid, "untrusted", *since),
        Trouble::CertificateSoon { until } => (Reason::CertificateSoon, "certificate", *until),
        Trouble::DomainSoon { until, .. } => (Reason::DomainSoon, "domain", *until),
        // Kommt eine neue Art Fehler dazu, ist es eine neue Sache.
        Trouble::Faults { faults } => (
            Reason::SiteFaults,
            "faults",
            faults.iter().map(|f| f.first).max().unwrap_or_default(),
        ),
    };
    let subject = match trouble {
        Trouble::DomainSoon { name, .. } => name,
        _ => host,
    };
    Item {
        project: Some(project.to_path_buf()),
        subject: shorten(subject, SUBJECT),
        ..item(
            format!("live:{}:{name}:{mark}", project.display()),
            Kind::Live,
            reason,
            Place::Live,
            at,
        )
    }
}

/// Wie [`live`], nur sagt es bei Fehlern im Programm, wie weit die Reparatur
/// ist (ADR-0150). `None`, solange daran gearbeitet wird: Dann braucht es den
/// Menschen nicht.
pub fn repaired(
    project: &Path,
    host: &str,
    trouble: &Trouble,
    report: Option<&MendReport>,
    at: i64,
) -> Option<Item> {
    let mut item = live(project, host, trouble, at);
    if let (Trouble::Faults { .. }, Some(report)) = (trouble, report) {
        match report {
            MendReport::Underway { waits: false } => return None,
            MendReport::Ready { at: mended, .. } => {
                item.reason = Reason::FixReady;
                item.id = format!("live:{}:fix:{mended}", project.display());
            }
            MendReport::Underway { waits: true } | MendReport::GivenUp { .. } => {}
        }
    }
    Some(item)
}

/// Die Fassung im Netz hat eine bekannte Lücke (ADR-0162). Den Menschen braucht es
/// erst, wenn die Korrektur bereitliegt und nicht von selbst online geht
/// (`alone`), oder bei Schadsoftware. `since` ändert sich mit jeder neuen Lücke.
pub fn gaps(
    project: &Path,
    host: &str,
    standing: &Standing,
    alone: bool,
    since: i64,
) -> Option<Item> {
    let (reason, name, gaps) = match standing {
        Standing::Ready { closes, .. } if !alone => (Reason::GapReady, "ready", closes),
        Standing::Open { gaps } if gaps.iter().any(|g| g.harmful) => {
            (Reason::GapHarmful, "harmful", gaps)
        }
        _ => return None,
    };
    let blocks: Vec<&str> = gaps.iter().map(|g| g.block.as_str()).collect();
    Some(Item {
        project: Some(project.to_path_buf()),
        subject: shorten(host, SUBJECT),
        detail: shorten(&blocks.join(", "), DETAIL),
        ..item(
            format!("gap:{}:{name}:{since}", project.display()),
            Kind::Live,
            reason,
            Place::Shield,
            since,
        )
    })
}

/// DEVwerft hat die Korrektur ohne Nachfrage veröffentlicht.
pub fn gap_closed(project: &Path, host: &str, at: i64) -> Item {
    corrected(project, host, Reason::GapClosed, at)
}

/// Danach lief die Seite nicht wie geprüft, blieb aber online.
pub fn gap_shaky(project: &Path, host: &str, at: i64) -> Item {
    corrected(project, host, Reason::GapShaky, at)
}

fn corrected(project: &Path, host: &str, reason: Reason, at: i64) -> Item {
    Item {
        project: Some(project.to_path_buf()),
        subject: shorten(host, SUBJECT),
        ..item(
            format!("done:gap:{}", project.display()),
            Kind::Done,
            reason,
            Place::Shield,
            at,
        )
    }
}

/// Menschen haben im Produkt etwas gemeldet. Kommt eine Meldung dazu, ist es
/// eine neue Sache. Ihre Worte stehen nicht im Posteingang.
pub fn reports(project: &Path, host: &str, reports: &[Report], at: i64) -> Option<Item> {
    let newest = reports.first()?;
    Some(Item {
        project: Some(project.to_path_buf()),
        subject: shorten(host, SUBJECT),
        ..item(
            format!("reports:{}:{}", project.display(), newest.id),
            Kind::Live,
            Reason::SiteReports,
            Place::Reports,
            at,
        )
    })
}

/// Arbeit im Hintergrund wartet, weil im Projekt Neues nicht freigegeben ist.
pub fn trust(project: &Path, files: &[String], at: i64) -> Item {
    Item {
        project: Some(project.to_path_buf()),
        subject: shorten(&files.join(", "), SUBJECT),
        ..item(
            format!("trust:{}", project.display()),
            Kind::Approval,
            Reason::Trust,
            Place::Trust,
            at,
        )
    }
}

/// Arbeit im Hintergrund wartet auf Budget. `month` (z. B. `2026-12`) gehört
/// zur Kennung, damit es im nächsten Monat eine neue Sache ist.
pub fn budget(project: &Path, stop: &BudgetStop, month: &str, at: i64) -> Item {
    let total = match stop {
        BudgetStop::Exceeded(block) => block.scope == BudgetScope::Total,
        BudgetStop::Damaged => true,
        BudgetStop::Unreadable(_) => false,
    };
    let scope = if total {
        "alles".to_string()
    } else {
        project.display().to_string()
    };
    Item {
        project: (!total).then(|| project.to_path_buf()),
        detail: stop.to_string(),
        ..item(
            format!("budget:{month}:{scope}"),
            Kind::Question,
            match stop {
                BudgetStop::Damaged => Reason::Damaged,
                _ => Reason::Budget,
            },
            Place::Budget,
            at,
        )
    }
}

/// Ein Agent darf mit seiner Anmeldung nicht ohne den Menschen arbeiten.
/// Dieselbe Anmeldung gilt meist überall, deshalb ein Eintrag je Agent.
pub fn account(barred: &Barred, at: i64) -> Item {
    Item {
        subject: barred.harness.label().to_string(),
        detail: barred.to_string(),
        ..item(
            format!("account:{}", barred.harness.program()),
            Kind::Paused,
            Reason::Account,
            Place::Models,
            at,
        )
    }
}

/// Dieselbe Ursache zeigt sich manchmal an zwei Stellen: „Mein Produkt“ wartet
/// auf Freigabe oder Budget und nebenher auch der Hintergrund. Dann bleibt nur
/// der Eintrag des Produkts, denn dort geht es weiter.
pub fn one_cause(items: Vec<Item>) -> Vec<Item> {
    let product = |reason: Reason, project: Option<&Path>| {
        items.iter().any(|i| {
            i.place == Place::Product
                && i.reason == reason
                && project.is_none_or(|p| i.project.as_deref() == Some(p))
        })
    };
    let keep: Vec<bool> = items
        .iter()
        .map(|i| match i.place {
            Place::Trust | Place::Budget => !product(i.reason, i.project.as_deref()),
            _ => true,
        })
        .collect();
    items
        .into_iter()
        .zip(keep)
        .filter_map(|(item, keep)| keep.then_some(item))
        .collect()
}
