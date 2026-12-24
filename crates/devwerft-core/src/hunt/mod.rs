//! Geführte Fehlersuche über Commits (ADR-0080): Die App prüft alte Stände mit
//! einem Befehl, halbiert die verdächtigen Commits und nennt den, seit dem der
//! Fehler auftritt.
//!
//! Dabei läuft Code aus alten Commits. Er liegt in einem eigenen Ordner ohne
//! Verbindung zum Repository (`git::Stage`), startet nur über den übergebenen
//! [`DirRunner`] (in der App abgeschottet, ADR-0043) und nie einen Agenten.
//! Einstellungen für Agenten aus alten Ständen lädt deshalb niemand.

mod brief;
mod check;
mod options;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::care::DirRunner;
use crate::copies::{CopyError, carried_file, parse_commands};
use crate::git::{CommitInfo, GitError, Repo, Stage};
pub use brief::{Answer, brief};
use check::Room;
pub use options::{Options, options};

/// So viele Stände ohne klares Ergebnis nimmt eine Suche hin.
const MAX_UNCLEAR: usize = 12;
/// Mehr Verdächtige zeigt die Oberfläche nicht.
const MAX_SUSPECTS: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum HuntError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Command(#[from] CopyError),
    #[error("Gib den Befehl an, der den Fehler zeigt.")]
    NoCheck,
    #[error("Es gibt noch keinen Commit, der sich prüfen ließe.")]
    NoCommits,
    #[error("Der gute Stand muss vor dem jetzigen liegen: {0}")]
    NotBefore(String),
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuntRequest {
    /// Befehl, der gelingt, wenn der Fehler nicht da ist.
    pub check: String,
    /// Befehle, die einen Stand startklar machen, einer je Zeile.
    #[serde(default)]
    pub setup: String,
    /// Dateien aus dem jetzigen Projektordner, die in jedem Stand liegen sollen,
    /// etwa ein neuer Test. Relativ zum Projektordner.
    #[serde(default)]
    pub carry: Vec<String>,
    /// Letzter Stand ohne den Fehler. `None`: Die App sucht selbst einen.
    #[serde(default)]
    pub good: Option<String>,
    /// Nur Fehlschläge mit diesem Text zählen als der gesuchte Fehler.
    #[serde(default)]
    pub message: Option<String>,
    /// Was der Mensch über den Fehler sagt, für die Erklärung.
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Der Fehler ist hier nicht da.
    Good,
    Bad,
    /// Der Stand ließ sich nicht prüfen.
    Unclear,
}

/// Warum ein Stand kein klares Ergebnis hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// Der Stand ließ sich nicht herstellen.
    Checkout,
    /// Der Einrichtungsbefehl ist gescheitert.
    Setup,
    /// Programm oder Skript gibt es hier nicht.
    Missing,
    /// Der Befehl ist mit einer anderen Meldung gescheitert.
    OtherMessage,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub commit: CommitInfo,
    pub verdict: Verdict,
    pub reason: Option<Reason>,
    /// Fehlerstellen und Ende der Ausgabe, leer bei einem guten Stand.
    pub output: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Activity {
    LayingOut,
    SettingUp,
    Checking,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum Outcome {
    Found {
        commit: CommitInfo,
        /// Beim zweiten Mal kam dasselbe heraus.
        steady: bool,
    },
    /// Einer davon, genauer ging es nicht.
    Suspects {
        commits: Vec<CommitInfo>,
        total: usize,
    },
    /// Der jetzige gesicherte Stand zeigt den Fehler nicht.
    NotShown,
    /// Der Fehler war schon im ältesten geprüften Stand da.
    Always {
        oldest: CommitInfo,
    },
    /// Der jetzige oder der genannte gute Stand ließ sich nicht prüfen.
    Unusable {
        step: Step,
    },
    Stopped,
}

/// Stand der Suche, für die Anzeige.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HuntState {
    pub activity: Option<Activity>,
    pub current: Option<CommitInfo>,
    /// Commits, die noch in Frage kommen.
    pub left: Option<usize>,
    pub steps: Vec<Step>,
    pub outcome: Option<Outcome>,
}

/// Was eine Suche braucht, außer dem Auftrag.
pub struct Hunt<'a, R: DirRunner> {
    pub repo: &'a Repo,
    /// Ordner des Projekts, vielleicht ein Unterordner des Repositorys.
    pub project: &'a Path,
    /// Eigener Ordner für die alten Stände. Er wird vorher und nachher geleert.
    pub place: &'a Path,
    pub runner: &'a R,
    pub cancel: &'a AtomicBool,
}

/// Sucht den Commit, seit dem der Fehler auftritt. `on` erfährt jeden Schritt.
pub fn hunt<R: DirRunner>(
    hunt: &Hunt<'_, R>,
    request: &HuntRequest,
    on: &mut dyn FnMut(&HuntState),
) -> Result<HuntState, HuntError> {
    let repo = hunt.repo;
    let check = parse_commands(&request.check)?
        .into_iter()
        .next()
        .ok_or(HuntError::NoCheck)?;
    let mut carry = Vec::new();
    for path in request.carry.iter().filter(|p| !p.trim().is_empty()) {
        carry.push(carried_file(hunt.project, path)?);
    }
    // Ein Test, den es erst seit eben gibt, fehlte sonst in jedem alten Stand, und
    // der sähe kaputt aus.
    for path in options::new_files(repo, hunt.project)? {
        let named = check
            .iter()
            .skip(1)
            .any(|arg| arg.strip_prefix("./").unwrap_or(arg) == path);
        if named && !request.carry.iter().any(|p| p.trim() == path) {
            carry.push(carried_file(hunt.project, &path)?);
        }
    }
    let line = repo.straight_line()?;
    let head = line.first().ok_or(HuntError::NoCommits)?.clone();
    let good = match request.good.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(name) => {
            let sha = repo.commit_named(name)?;
            if !repo.is_before(&sha, &head)? {
                return Err(HuntError::NotBefore(name.to_string()));
            }
            Some(sha)
        }
    };
    // Liegt das Projekt in einem Unterordner, läuft auch die Prüfung dort.
    let inside = repo.path_from(hunt.project, "x")?;
    let mut search = Search {
        repo,
        cancel: hunt.cancel,
        room: Room {
            repo,
            project: hunt.project,
            prefix: PathBuf::from(inside.strip_suffix('x').unwrap_or_default()),
            stage: Stage::new(hunt.place)?,
            runner: hunt.runner,
            cancel: hunt.cancel,
            setup: parse_commands(&request.setup)?,
            check,
            carry,
            message: request
                .message
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(String::from),
            ready: None,
        },
        state: HuntState::default(),
        on,
    };
    let outcome = search.run(&line, head, good)?;
    search.state.outcome = Some(outcome);
    search.state.activity = None;
    search.state.current = None;
    (search.on)(&search.state);
    Ok(search.state)
}

struct Search<'a, R: DirRunner> {
    repo: &'a Repo,
    cancel: &'a AtomicBool,
    room: Room<'a, R>,
    state: HuntState,
    on: &'a mut dyn FnMut(&HuntState),
}

/// Warum die Suche vorzeitig endet.
enum Stop {
    /// Der Mensch hat angehalten.
    Asked,
    /// Es gibt schon ein Ergebnis.
    Early(Outcome),
    Git(GitError),
}

impl From<GitError> for Stop {
    fn from(err: GitError) -> Self {
        Stop::Git(err)
    }
}

/// Verdächtig ist, was nach `good` kam, bis einschließlich `bad`.
struct Range {
    bad: String,
    good: String,
}

fn range(line: &[String], bad: usize, good: usize) -> Range {
    Range {
        bad: line[bad].clone(),
        good: line[good].clone(),
    }
}

impl<R: DirRunner> Search<'_, R> {
    fn run(
        &mut self,
        line: &[String],
        head: String,
        good: Option<String>,
    ) -> Result<Outcome, HuntError> {
        let result = self
            .range(line, head, good)
            .and_then(|range| self.halve(range));
        match result {
            Ok(outcome) | Err(Stop::Early(outcome)) => Ok(outcome),
            Err(Stop::Asked) => Ok(Outcome::Stopped),
            Err(Stop::Git(err)) => Err(err.into()),
        }
    }

    fn range(
        &mut self,
        line: &[String],
        head: String,
        good: Option<String>,
    ) -> Result<Range, Stop> {
        // Zeigt der Befehl den Fehler jetzt nicht, wäre jede Suche sinnlos.
        let step = self.test(&head)?;
        match step.verdict {
            Verdict::Bad => {}
            Verdict::Good => return Err(Stop::Early(Outcome::NotShown)),
            Verdict::Unclear => return Err(Stop::Early(Outcome::Unusable { step })),
        }
        let Some(good) = good else {
            return self.look_back(line);
        };
        let step = self.test(&good)?;
        match step.verdict {
            Verdict::Good => Ok(Range { bad: head, good }),
            Verdict::Bad => Err(Stop::Early(Outcome::Always {
                oldest: step.commit,
            })),
            Verdict::Unclear => Err(Stop::Early(Outcome::Unusable { step })),
        }
    }

    /// Geht in immer größeren Schritten zurück, bis der Fehler nicht mehr da ist.
    fn look_back(&mut self, line: &[String]) -> Result<Range, Stop> {
        let last = line.len() - 1;
        let (mut bad, mut back, mut at) = (0, 1, 0);
        // Der jüngste unklare Stand vor allen, die den Fehler sicher haben.
        let mut unclear = None;
        while at < last {
            at = back.min(last);
            back *= 2;
            match self.test(&line[at])?.verdict {
                Verdict::Good => return Ok(range(line, bad, at)),
                Verdict::Bad => (bad, unclear) = (at, None),
                Verdict::Unclear => unclear = unclear.or(Some(at)),
            }
        }
        // Ganz alte Stände lassen sich oft nicht mehr prüfen, weil es den Test oder
        // die Datei noch nicht gab. Der gute Stand kann trotzdem kurz davor liegen.
        while let Some(edge) = unclear.filter(|edge| edge - bad > 1) {
            let middle = bad + (edge - bad) / 2;
            match self.test(&line[middle])?.verdict {
                Verdict::Good => return Ok(range(line, bad, middle)),
                Verdict::Bad => bad = middle,
                Verdict::Unclear => unclear = Some(middle),
            }
        }
        let oldest = self.repo.commit_info(&line[bad])?;
        Err(Stop::Early(Outcome::Always { oldest }))
    }

    fn halve(&mut self, Range { mut bad, good }: Range) -> Result<Outcome, Stop> {
        let mut good = vec![good];
        let mut unclear: Vec<String> = Vec::new();
        loop {
            let suspects = self.repo.suspects(&bad, &good)?;
            self.state.left = Some(suspects.len());
            if suspects.len() <= 1 {
                return self.found(&bad);
            }
            let open: Vec<&String> = suspects
                .iter()
                .filter(|id| **id != bad && !unclear.contains(id))
                .collect();
            if open.is_empty() || unclear.len() >= MAX_UNCLEAR {
                return Ok(self.undecided(&suspects)?);
            }
            let next = open[choose(open.len(), unclear.len())].clone();
            match self.test(&next)?.verdict {
                Verdict::Good => good.push(next),
                Verdict::Bad => bad = next,
                Verdict::Unclear => unclear.push(next),
            }
        }
    }

    /// Prüft den Fund und seinen Vorgänger noch einmal: Ein Test, der mal so und
    /// mal so ausgeht, würde sonst einen Unschuldigen treffen.
    fn found(&mut self, id: &str) -> Result<Outcome, Stop> {
        let mut steady = self.examine(id)?.verdict == Verdict::Bad;
        if let Some(before) = self.repo.first_parent(id)? {
            steady &= self.examine(&before)?.verdict == Verdict::Good;
        }
        let commit = self.repo.commit_info(id)?;
        Ok(Outcome::Found { commit, steady })
    }

    fn undecided(&self, suspects: &[String]) -> Result<Outcome, GitError> {
        let mut commits = suspects
            .iter()
            .map(|id| self.repo.commit_info(id))
            .collect::<Result<Vec<_>, _>>()?;
        commits.sort_by_key(|c| std::cmp::Reverse(c.time));
        commits.truncate(MAX_SUSPECTS);
        Ok(Outcome::Suspects {
            commits,
            total: suspects.len(),
        })
    }

    fn test(&mut self, id: &str) -> Result<Step, Stop> {
        let step = self.examine(id)?;
        self.state.steps.push(step.clone());
        (self.on)(&self.state);
        Ok(step)
    }

    fn examine(&mut self, id: &str) -> Result<Step, Stop> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Asked);
        }
        let commit = self.repo.commit_info(id)?;
        self.state.current = Some(commit.clone());
        let (state, on) = (&mut self.state, &mut self.on);
        let result = self.room.examine(id, &mut |activity| {
            state.activity = Some(activity);
            on(state);
        });
        // Ein abgebrochener Befehl sagt nichts über den Stand aus.
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Stop::Asked);
        }
        Ok(Step {
            commit,
            verdict: result.verdict,
            reason: result.reason,
            output: result.output,
        })
    }
}

/// Vorn steht der beste Kandidat. Ließ sich einer nicht prüfen, gilt das oft auch
/// für seine Nachbarn: Dann etwas weiter weg versuchen.
fn choose(open: usize, unclear: usize) -> usize {
    const STEP: usize = 382;
    open * (unclear * STEP % 1000) / 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nach_unklaren_staenden_wird_weiter_weg_gesucht() {
        assert_eq!(choose(100, 0), 0);
        assert_eq!(choose(100, 1), 38);
        for unclear in 0..MAX_UNCLEAR {
            assert!(choose(1, unclear) < 1);
            assert!(choose(7, unclear) < 7);
        }
    }
}
