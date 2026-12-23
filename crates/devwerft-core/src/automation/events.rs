//! Findet Neues beim Git-Dienst. Es gibt keinen Server, der etwas meldet: Die
//! App fragt nach und merkt sich in [`Seen`], bis wohin alles bekannt ist.
//!
//! Der erste Blick nimmt nur den Stand auf. Was es beim Einschalten schon gab,
//! löst deshalb nichts aus.

use chrono::DateTime;
use serde::{Deserialize, Serialize};

use super::{Cause, CiResult, Filter, Trigger};
use crate::ciwatch::FailedCheck;
use crate::foreign::{Hidden, Source, clean, clean_line};
use crate::forge::{CiState, Forge, ForgeError, Issue, LIST_LIMIT, RepoComment, Since};
use crate::harness::shorten;

/// So viele neueste Issues sieht ein Blick.
const ISSUES: usize = 100;
/// So viele Kommentare auf einmal. Der Rest kommt beim nächsten Blick.
const COMMENTS: usize = LIST_LIMIT;
/// Fragt etwas weiter zurück, falls die Uhren nicht gleich gehen.
const OVERLAP: i64 = 3600;
/// So weit schaut der Probelauf nach einem Kommentar als Beispiel.
const EXAMPLE: i64 = 30 * 24 * 3600;
const CI_KEPT: usize = 50;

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
}

/// Etwas Neues beim Dienst. Alle Texte sind schon bereinigt (ADR-0046), aber
/// weiterhin von Dritten.
#[derive(Debug, Clone, PartialEq, Eq)]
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

    pub(super) fn source(&self) -> Source {
        match self.cause {
            Cause::Comment => Source::Comment,
            Cause::Ci => Source::CiLog,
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
/// Stand auf. Zeitpläne und CI fragen hier nicht, siehe [`ci`].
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
        Trigger::Schedule(_) | Trigger::Ci { .. } => Ok(None),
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
        Trigger::Schedule(_) | Trigger::Ci { .. } => Ok(None),
    }
}

/// Der jetzige CI-Stand als Beispiel für den Probelauf.
pub fn ci_example(look: &CiLook<'_>) -> Option<Event> {
    matches!(look.state, CiState::Success | CiState::Failure).then(|| Event::ci(look))
}
