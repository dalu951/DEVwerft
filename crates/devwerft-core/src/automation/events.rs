//! Findet Neues beim Git-Dienst, am Produkt und in DEVwerft selbst. Es gibt
//! keinen Server, der etwas meldet: Die App fragt nach und merkt sich in
//! [`Seen`], bis wohin alles bekannt ist. Verglichen werden Nummern und Namen,
//! keine Uhrzeiten, sonst zählte eine verstellte Uhr etwas doppelt oder nie.
//!
//! Der erste Blick nimmt nur den Stand auf. Was es beim Einschalten schon gab,
//! löst deshalb nichts aus.

use std::collections::BTreeSet;

use chrono::DateTime;
use serde::{Deserialize, Serialize};

use super::{Automation, Cause, CiResult, Filter, ProductChange, Run, RunStatus, Trigger};
use crate::care::Version;
use crate::care::autopilot::RunReport;
use crate::ciwatch::FailedCheck;
use crate::foreign::{Hidden, Source, clean, clean_line};
use crate::forge::{
    CiState, Forge, ForgeError, Issue, LIST_LIMIT, PrState, PullRequestDetail, RepoComment, Since,
};
use crate::harness::shorten;
use crate::uptime::{Answer, Turn, host};

/// So viele neueste Issues sieht ein Blick.
const ISSUES: usize = 100;
/// So viele Kommentare auf einmal. Der Rest kommt beim nächsten Blick.
const COMMENTS: usize = LIST_LIMIT;
/// Fragt etwas weiter zurück, falls die Uhren nicht gleich gehen.
const OVERLAP: i64 = 3600;
/// So weit schaut der Probelauf nach einem Kommentar als Beispiel.
const EXAMPLE: i64 = 30 * 24 * 3600;
const CI_KEPT: usize = 50;
/// So viele der jüngsten Pull Requests sieht ein Blick, dazu alle, die offen waren.
const PULLS: usize = 100;

/// Bis wohin alles bekannt ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Seen {
    Issues {
        last: u64,
    },
    Comments {
        last: u64,
        /// Ältere Kommentare zählen nie, auch wenn jemand sie jetzt bearbeitet.
        from: i64,
        since: i64,
    },
    Ci {
        /// Frühere Commits zählen nur, wenn ihre CI beim Zusehen fertig wurde.
        from: i64,
        /// Schon gesehene Ergebnisse, `Commit:Ergebnis`.
        done: Vec<String>,
        pending: Option<String>,
    },
    Merged {
        /// Höchste bekannte Nummer.
        last: u64,
        /// Pull Requests, die beim letzten Blick offen waren.
        open: Vec<u64>,
    },
    Releases {
        known: BTreeSet<String>,
    },
    Product {
        last: u64,
    },
    Care {
        /// Beginn und Ende der jüngsten Prüfung.
        last: Option<(i64, i64)>,
    },
    After {
        /// Nummer des jüngsten beendeten Laufs.
        last: u64,
    },
}

/// Etwas Neues beim Dienst. Alle Texte sind schon bereinigt (ADR-0046), aber
/// weiterhin von Dritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub cause: Cause,
    pub title: String,
    pub url: String,
    pub author: String,
    pub labels: Vec<String>,
    pub body: String,
    pub hidden: Vec<Hidden>,
}

/// Was ein Blick ergeben hat. Ist `events` leer, darf `seen` gleich gespeichert
/// werden. Sonst nur zusammen mit dem Lauf, der sie abarbeitet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub events: Vec<Event>,
    pub seen: Seen,
}

/// Stand der CI für den aktuellen Commit eines Projekts.
#[derive(Debug, Clone, Copy)]
pub struct CiLook<'a> {
    pub branch: Option<&'a str>,
    pub sha: &'a str,
    pub committed: i64,
    pub state: CiState,
    pub url: Option<&'a str>,
    pub failures: &'a [FailedCheck],
}

impl Event {
    fn issue(issue: &Issue) -> Self {
        let source = Source::Issue;
        let mut hidden = Vec::new();
        let mut line = |text: &str| clean_line(source, text).collect(&mut hidden);
        let title = format!("#{} {}", issue.number, line(&issue.title));
        let url = line(&issue.html_url);
        let author = line(&issue.author);
        let labels = issue.labels.iter().map(|l| line(l)).collect();
        Self {
            cause: Cause::Issue,
            title,
            url,
            author,
            labels,
            body: clean(source, &issue.body).collect(&mut hidden),
            hidden,
        }
    }

    fn comment(comment: &RepoComment) -> Self {
        let source = Source::Comment;
        let mut hidden = Vec::new();
        let body = clean(source, &comment.body).collect(&mut hidden);
        let mut line = |text: &str| clean_line(source, text).collect(&mut hidden);
        Self {
            cause: Cause::Comment,
            title: format!("{} {}", line(&comment.on), shorten(&body, 80)),
            url: line(&comment.html_url),
            author: line(&comment.author),
            labels: Vec::new(),
            body,
            hidden,
        }
    }

    fn ci(look: &CiLook<'_>) -> Self {
        let source = Source::CiLog;
        let mut hidden = Vec::new();
        let mut body = String::new();
        for check in look.failures {
            let name = clean_line(source, &check.name).collect(&mut hidden);
            body.push_str(&format!("Failed check: {name}\n"));
            if let Some(excerpt) = &check.excerpt {
                body.push_str(&clean(source, excerpt).collect(&mut hidden));
                body.push('\n');
            }
            hidden.extend(check.hidden.iter().cloned());
        }
        let sha: String = look.sha.chars().take(7).collect();
        let result = if look.state == CiState::Failure {
            "failed"
        } else {
            "passed"
        };
        let branch = look
            .branch
            .map(|b| format!(" ({})", clean_line(source, b).text));
        Self {
            cause: Cause::Ci,
            title: format!("CI {result}: {sha}{}", branch.unwrap_or_default()),
            url: clean_line(source, look.url.unwrap_or_default()).text,
            author: String::new(),
            labels: Vec::new(),
            body,
            hidden,
        }
    }

    fn merged(detail: &PullRequestDetail) -> Self {
        let source = Source::PullRequest;
        let mut hidden = Vec::new();
        let pr = &detail.pr;
        let mut line = |text: &str| clean_line(source, text).collect(&mut hidden);
        let title = format!("#{} {}", pr.number, line(&pr.title));
        let branches = format!("{} → {}", line(&pr.head), line(&pr.base));
        let (url, author) = (line(&pr.html_url), line(&pr.author));
        let body = clean(source, &detail.body).collect(&mut hidden);
        Self {
            cause: Cause::Merged,
            title,
            url,
            author,
            labels: Vec::new(),
            body: format!("Branches: {branches}\n\n{body}"),
            hidden,
        }
    }

    /// Ein Anlass ohne Autor und Adresse.
    fn plain(cause: Cause, title: String, body: String) -> Self {
        Self {
            cause,
            title,
            url: String::new(),
            author: String::new(),
            labels: Vec::new(),
            body,
            hidden: Vec::new(),
        }
    }

    fn turn(turn: &Turn) -> Self {
        let host = host(&turn.url);
        let title = match turn.answer {
            Answer::Fine => format!("{host} ist wieder erreichbar."),
            Answer::Silent => format!("{host} antwortet nicht."),
            Answer::Status { code } => format!("{host} meldet den Fehler {code}."),
            Answer::Elsewhere => format!("Unter {host} erscheint eine andere Seite."),
            Answer::Untrusted => format!("Das Zertifikat von {host} gilt nicht."),
        };
        Self {
            url: turn.url.clone(),
            ..Self::plain(Cause::Product, title, String::new())
        }
    }

    fn care(report: &RunReport) -> Self {
        let source = Source::Care;
        let mut hidden = Vec::new();
        let mut body = String::new();
        for finding in &report.findings {
            let text = clean_line(source, &finding.text).collect(&mut hidden);
            body.push_str(&format!("- {}: {text}\n", finding.area));
        }
        if let Some(proposal) = &report.proposal {
            let title = clean_line(source, &proposal.title).collect(&mut hidden);
            body.push_str(&format!(
                "Open pull request with updates: {title} {}\n",
                proposal.url
            ));
        }
        let title = match report.findings.len() {
            0 => "Die Repo-Pflege hat nichts gefunden.".to_string(),
            1 => "Die Repo-Pflege hat etwas gefunden.".to_string(),
            count => format!("Die Repo-Pflege hat {count} Befunde."),
        };
        Self {
            hidden,
            ..Self::plain(Cause::Care, title, body)
        }
    }

    fn after(automation: &Automation, run: &Run) -> Self {
        let source = Source::Agent;
        let mut hidden = Vec::new();
        let mut body = clean(source, &run.outcome.report).collect(&mut hidden);
        if let Some(copy) = &run.outcome.worktree {
            let files: Vec<String> = run.outcome.files.iter().take(50).cloned().collect();
            let files = clean_line(source, &files.join(", ")).collect(&mut hidden);
            // Vorn, damit ein langer Bericht es nicht abschneidet.
            body = format!("Working copy: {copy}\nChanged files: {files}\n\n{body}");
        }
        let title = clean_line(source, &automation.draft.name).collect(&mut hidden);
        Self {
            hidden,
            ..Self::plain(Cause::After, title, body)
        }
    }

    pub(super) fn source(&self) -> Source {
        match self.cause {
            Cause::Comment => Source::Comment,
            Cause::Ci => Source::CiLog,
            Cause::Merged => Source::PullRequest,
            Cause::Release => Source::Commits,
            Cause::Product => Source::Page,
            Cause::Care => Source::Care,
            Cause::After => Source::Agent,
            _ => Source::Issue,
        }
    }

    /// Prüft den sichtbaren Text, damit nichts Verstecktes einen Lauf auslöst.
    fn passes(&self, filter: &Filter, me: Option<&str>) -> bool {
        let needle = filter.contains.to_lowercase();
        let found = needle.is_empty()
            || [&self.title, &self.body]
                .into_iter()
                .chain(&self.labels)
                .any(|text| text.to_lowercase().contains(&needle));
        found && (!filter.mine_only || me.is_some_and(|me| self.author.eq_ignore_ascii_case(me)))
    }
}

fn unix(time: &str) -> i64 {
    DateTime::parse_from_rfc3339(time).map_or(0, |t| t.timestamp())
}

fn my_login(forge: &dyn Forge, filter: &Filter) -> Result<Option<String>, ForgeError> {
    filter
        .mine_only
        .then(|| forge.current_user().map(|user| user.login))
        .transpose()
}

/// Fragt den Dienst nach Neuem seit `seen`. Ohne `seen` nimmt der Blick nur den
/// Stand auf. Alles, was keinen Dienst braucht, hat eine eigene Funktion, z. B. [`ci`].
pub fn poll(
    forge: &dyn Forge,
    repo: &str,
    trigger: &Trigger,
    seen: Option<&Seen>,
    now: i64,
) -> Result<Option<Batch>, ForgeError> {
    match trigger {
        Trigger::Issue(filter) => issues(forge, repo, filter, seen).map(Some),
        Trigger::Comment(filter) => comments(forge, repo, filter, seen, now).map(Some),
        Trigger::Merged(filter) => merged(forge, repo, filter, seen).map(Some),
        _ => Ok(None),
    }
}

fn issues(
    forge: &dyn Forge,
    repo: &str,
    filter: &Filter,
    seen: Option<&Seen>,
) -> Result<Batch, ForgeError> {
    let mut list = forge.newest_issues(repo, ISSUES)?.items;
    list.sort_by_key(|i| i.number);
    let newest = list.last().map_or(0, |i| i.number);
    let Some(Seen::Issues { last }) = seen else {
        return Ok(Batch {
            events: Vec::new(),
            seen: Seen::Issues { last: newest },
        });
    };
    list.retain(|i| i.number > *last);
    let me = if list.is_empty() {
        None
    } else {
        my_login(forge, filter)?
    };
    Ok(Batch {
        events: list
            .iter()
            .map(Event::issue)
            .filter(|e| e.passes(filter, me.as_deref()))
            .collect(),
        seen: Seen::Issues {
            last: newest.max(*last),
        },
    })
}

fn comments(
    forge: &dyn Forge,
    repo: &str,
    filter: &Filter,
    seen: Option<&Seen>,
    now: i64,
) -> Result<Batch, ForgeError> {
    let (last, from, since) = match seen {
        Some(Seen::Comments { last, from, since }) => (*last, *from, *since),
        _ => (0, now, now),
    };
    let found = forge.recent_comments(repo, Since::at(since - OVERLAP), COMMENTS)?;
    let mut list = found.items;
    list.sort_by_key(|c| c.id);
    let newest = list.last().map_or(last, |c| c.id.max(last));
    // Gibt es noch mehr, beginnt der nächste Blick beim letzten Geladenen.
    let since = match list.iter().map(|c| unix(&c.created_at)).max() {
        Some(latest) if found.truncated => latest.max(since),
        _ => now,
    };
    let known = seen.is_some();
    list.retain(|c| known && c.id > last && unix(&c.created_at) >= from);
    let me = if list.is_empty() {
        None
    } else {
        my_login(forge, filter)?
    };
    Ok(Batch {
        events: list
            .iter()
            .map(Event::comment)
            .filter(|e| e.passes(filter, me.as_deref()))
            .collect(),
        seen: Seen::Comments {
            last: newest,
            from,
            since,
        },
    })
}

/// Nur Zustände und Nummern zählen: Nicht jeder Dienst sagt, wann etwas
/// zusammengeführt wurde.
fn merged(
    forge: &dyn Forge,
    repo: &str,
    filter: &Filter,
    seen: Option<&Seen>,
) -> Result<Batch, ForgeError> {
    let open = forge.load_pull_requests(repo, PrState::Open, LIST_LIMIT)?;
    // GitLab zählt Zusammengeführtes nicht zu den geschlossenen.
    let recent = forge.load_pull_requests(repo, PrState::All, PULLS)?;
    let numbers = open.items.iter().chain(&recent.items).map(|pr| pr.number);
    let newest = numbers.max().unwrap_or(0);
    let mut open: BTreeSet<u64> = open.items.iter().map(|pr| pr.number).collect();
    let mut found = Vec::new();
    let mut last = newest;
    if let Some(Seen::Merged {
        last: known,
        open: watched,
    }) = seen
    {
        last = newest.max(*known);
        // Offen gewesen und jetzt weg, oder seither entstanden und schon zu.
        let gone = watched.iter().copied().filter(|n| !open.contains(n));
        let quick = recent.items.iter().filter(|pr| pr.state != "open");
        let quick = quick.map(|pr| pr.number);
        let candidates: BTreeSet<u64> = gone.chain(quick.filter(|n| n > known)).collect();
        for number in candidates {
            let listed = recent.items.iter().find(|pr| pr.number == number);
            if listed.is_some_and(|pr| pr.state == "closed") {
                open.remove(&number);
                continue;
            }
            let detail = match forge.get_pull_request_detail(repo, number) {
                Ok(detail) => detail,
                Err(ForgeError::NotFound) => continue,
                Err(err) => return Err(err),
            };
            match detail.pr.state.as_str() {
                "merged" => {
                    open.remove(&number);
                    found.push(Event::merged(&detail));
                }
                // Fehlte nur in der Liste.
                "open" => {
                    open.insert(number);
                }
                _ => {}
            }
        }
    }
    let me = if found.is_empty() {
        None
    } else {
        my_login(forge, filter)?
    };
    found.retain(|e| e.passes(filter, me.as_deref()));
    Ok(Batch {
        events: found,
        seen: Seen::Merged {
            last,
            open: open.into_iter().collect(),
        },
    })
}

/// Neue Versionen unter den Tags des Projekts. Vorabversionen und andere Tags
/// zählen nicht, ein verschobener Tag zählt kein zweites Mal.
pub fn releases<'a>(tags: impl IntoIterator<Item = &'a str>, seen: Option<&Seen>) -> Batch {
    let mut versions: Vec<(Version, &str)> = tags
        .into_iter()
        .filter_map(|tag| Some((Version::parse(tag)?, tag)))
        .collect();
    versions.sort();
    let mut events = Vec::new();
    let mut known = BTreeSet::new();
    if let Some(Seen::Releases { known: before }) = seen {
        known.clone_from(before);
        events = versions
            .iter()
            .filter(|(_, tag)| !before.contains(*tag))
            .map(|(_, tag)| Event::plain(Cause::Release, tag.to_string(), String::new()))
            .collect();
    }
    known.extend(versions.into_iter().map(|(_, tag)| tag.to_string()));
    Batch {
        events,
        seen: Seen::Releases { known },
    }
}

/// Was der Wächter am Produkt bemerkt hat.
pub fn product(turns: &[Turn], on: ProductChange, seen: Option<&Seen>) -> Batch {
    let newest = turns.last().map_or(0, |t| t.number);
    let last = match seen {
        // Kleiner, wenn der Stand des Wächters verloren ging und neu beginnt.
        Some(Seen::Product { last }) if *last <= newest => *last,
        Some(_) => 0,
        None => newest,
    };
    let wanted = |turn: &&Turn| match on {
        ProductChange::Any => true,
        ProductChange::Down => turn.answer != Answer::Fine,
        ProductChange::Up => turn.answer == Answer::Fine,
    };
    Batch {
        events: turns
            .iter()
            .filter(|t| t.number > last)
            .filter(wanted)
            .map(Event::turn)
            .collect(),
        seen: Seen::Product { last: newest },
    }
}

/// Neue Prüfungen des Autopiloten. `history` beginnt mit der jüngsten.
pub fn care(history: &[RunReport], seen: Option<&Seen>) -> Batch {
    let key = |report: &RunReport| (report.started, report.finished);
    let mut events: Vec<Event> = match seen {
        Some(Seen::Care { last }) => history
            .iter()
            .take_while(|report| Some(key(report)) != *last)
            .map(Event::care)
            .collect(),
        _ => Vec::new(),
    };
    events.reverse();
    Batch {
        events,
        seen: Seen::Care {
            last: history.first().map(key),
        },
    }
}

/// Fertige Läufe einer anderen Automation. Gescheiterte, angehaltene und
/// Probeläufe geben nichts weiter.
pub fn finished(automation: &Automation, seen: Option<&Seen>) -> Batch {
    let number = |run: &Run| {
        let number = run.id.rsplit_once('-').map(|(_, number)| number);
        number.and_then(|n| n.parse().ok()).unwrap_or(0)
    };
    let over = automation
        .runs
        .iter()
        .filter(|run| run.status != RunStatus::Running);
    let newest: u64 = over.clone().map(number).max().unwrap_or(0);
    let last = match seen {
        Some(Seen::After { last }) => *last,
        _ => newest,
    };
    let mut events: Vec<Event> = over
        .filter(|run| number(run) > last)
        .filter(|run| run.status == RunStatus::Done && run.cause != Cause::Trial)
        .map(|run| Event::after(automation, run))
        .collect();
    events.reverse();
    Batch {
        events,
        seen: Seen::After {
            last: newest.max(last),
        },
    }
}

/// Ist für den aktuellen Commit ein CI-Lauf fertig geworden? `look` ist `None`,
/// solange der Dienst den Commit nicht kennt.
pub fn ci(look: Option<&CiLook<'_>>, on: CiResult, seen: Option<&Seen>, now: i64) -> Batch {
    let first = seen.is_none();
    let (from, mut done, mut pending) = match seen {
        Some(Seen::Ci {
            from,
            done,
            pending,
        }) => (*from, done.clone(), pending.clone()),
        _ => (now, Vec::new(), None),
    };
    let mut events = Vec::new();
    if let Some(look) = look {
        let word = match look.state {
            CiState::Success => Some("green"),
            CiState::Failure => Some("red"),
            CiState::Pending => {
                pending = Some(look.sha.to_string());
                None
            }
            CiState::None => None,
        };
        let key = word.map(|word| format!("{}:{word}", look.sha));
        if let Some(key) = key.filter(|key| !done.contains(key)) {
            let watched = pending.as_deref() == Some(look.sha);
            let wanted = match on {
                CiResult::Any => true,
                CiResult::Red => look.state == CiState::Failure,
                CiResult::Green => look.state == CiState::Success,
            };
            if !first && wanted && (watched || look.committed >= from) {
                events.push(Event::ci(look));
            }
            done.push(key);
            let surplus = done.len().saturating_sub(CI_KEPT);
            done.drain(..surplus);
            if watched {
                pending = None;
            }
        }
    }
    Batch {
        events,
        seen: Seen::Ci {
            from,
            done,
            pending,
        },
    }
}

/// Das jüngste passende Ereignis, als Beispiel für den Probelauf.
pub fn example(
    forge: &dyn Forge,
    repo: &str,
    trigger: &Trigger,
    now: i64,
) -> Result<Option<Event>, ForgeError> {
    let pick = |events: Vec<Event>, filter: &Filter| {
        let me = my_login(forge, filter)?;
        Ok(events
            .into_iter()
            .rev()
            .find(|e| e.passes(filter, me.as_deref())))
    };
    match trigger {
        Trigger::Issue(filter) => {
            let mut list = forge.newest_issues(repo, ISSUES)?.items;
            list.sort_by_key(|i| i.number);
            pick(list.iter().map(Event::issue).collect(), filter)
        }
        Trigger::Comment(filter) => {
            let since = Since::at(now - EXAMPLE);
            let mut list = forge.recent_comments(repo, since, COMMENTS)?.items;
            list.sort_by_key(|c| c.id);
            pick(list.iter().map(Event::comment).collect(), filter)
        }
        Trigger::Merged(filter) => {
            let me = my_login(forge, filter)?;
            for pr in forge.load_pull_requests(repo, PrState::All, PULLS)?.items {
                if pr.state == "merged" {
                    let event = Event::merged(&forge.get_pull_request_detail(repo, pr.number)?);
                    if event.passes(filter, me.as_deref()) {
                        return Ok(Some(event));
                    }
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// Der jetzige CI-Stand als Beispiel für den Probelauf.
pub fn ci_example(look: &CiLook<'_>) -> Option<Event> {
    matches!(look.state, CiState::Success | CiState::Failure).then(|| Event::ci(look))
}

/// Das jüngste Ereignis, das `look` von Anfang an fände, als Beispiel für den
/// Probelauf. Nur für Auslöser, die keinen Dienst brauchen.
pub fn latest(trigger: &Trigger, look: impl FnOnce(Option<&Seen>) -> Batch) -> Option<Event> {
    let beginning = match trigger {
        Trigger::Release => Seen::Releases {
            known: BTreeSet::new(),
        },
        Trigger::Product { .. } => Seen::Product { last: 0 },
        Trigger::Care => Seen::Care { last: None },
        Trigger::After { .. } => Seen::After { last: 0 },
        _ => return None,
    };
    look(Some(&beginning)).events.pop()
}
