//! Codegesundheit (ADR-0161): Wo wird der Code unnötig groß? Gemessen werden
//! lange Dateien, Doppeltes und Unbenutztes in JavaScript und TypeScript, ohne
//! Modell und ohne etwas auszuführen. Einmal im Monat darf ein Agent einen
//! kleinen Fund aufräumen ([`tidy`]).
//!
//! Gemessen wird immer ein gesicherter Stand. So gibt es den Verlauf sofort,
//! und niemand muss dafür Messwerte sammeln. Im Zweifel fehlt ein Fund: Was
//! hier steht, soll stimmen.

mod brief;
mod doubles;
mod pr;
mod source;
mod store;
mod tidy;
mod unused;

use serde::{Deserialize, Serialize};

use crate::git::{GitError, Repo};
use source::Source;

pub use pr::pull_request;
pub use store::{Ending, HealthError, HealthStore, Page, REST, Tidy};
pub use tidy::{Kit, Play, Result as Tidied, Stage, Target, choose, tidy};

/// Ab so vielen Zeilen Code gilt eine Datei als lang.
pub const LONG: usize = 400;
/// Mehr Funde sieht sich niemand an. Gezählt werden alle.
const SHOWN: usize = 60;
/// So weit reicht der Verlauf zurück.
const MONTHS: i64 = 6;
const MONTH: i64 = 30 * 24 * 60 * 60;

/// Die Messwerte eines Stands. Zeilen sind Zeilen mit Code: ohne Kommentare,
/// Leerzeilen und Tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sum {
    pub files: usize,
    pub lines: usize,
    /// Lange Dateien und wie viele Zeilen sie zusammen über der Grenze sind.
    pub long: usize,
    pub excess: usize,
    /// Zeilen, die anderswo noch einmal stehen.
    pub doubled: usize,
    /// Unbenutzte Stellen und ihre Zeilen.
    pub unused: usize,
    pub dead: usize,
    /// Verzweigungen, als Maß dafür, wie verwickelt der Code ist.
    pub branches: usize,
}

impl Sum {
    /// Alles, was sich aufräumen ließe, in Zeilen.
    pub fn ballast(&self) -> usize {
        self.excess + self.doubled + self.dead
    }
}

/// In der Reihenfolge, in der aufgeräumt wird: das Ungefährlichste zuerst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Unused,
    Double,
    Long,
}

/// Zeilen ab 1, beide eingeschlossen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub from: usize,
    pub to: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Find {
    pub kind: Kind,
    /// Bei Doppeltem beide Stellen, sonst eine.
    pub places: Vec<Place>,
    /// Name des Unbenutzten. Fehlt, wenn es um die ganze Datei geht.
    pub name: Option<String>,
    /// So viele Zeilen ließen sich sparen oder verschieben.
    pub lines: usize,
}

impl Find {
    /// Bleibt gleich, auch wenn sich Zeilennummern verschieben.
    pub fn key(&self) -> String {
        let paths: Vec<&str> = self.places.iter().map(|p| p.path.as_str()).collect();
        let name = self.name.as_deref().unwrap_or_default();
        format!("{:?}|{}|{name}", self.kind, paths.join("|"))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Health {
    pub sum: Sum,
    /// Je Art die größten zuerst.
    pub finds: Vec<Find>,
}

/// Ein Punkt im Verlauf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Point {
    pub at: i64,
    #[serde(flatten)]
    pub sum: Sum,
}

/// Misst Dateien, Pfade mit `/`. Auch was kein Code ist, gehört dazu: Eine
/// Seite oder Einstellung kann etwas benutzen.
pub fn measure(files: &[(String, String)]) -> Health {
    let sources: Vec<Source> = files
        .iter()
        .filter_map(|(path, text)| Source::read(path, text))
        .collect();
    let mut sum = Sum {
        files: sources.len(),
        ..Sum::default()
    };
    let mut finds = Vec::new();
    for source in &sources {
        let size = source.size();
        sum.lines += size;
        sum.branches += source.branches();
        if size > LONG && !source.data {
            sum.long += 1;
            sum.excess += size - LONG;
            finds.push(Find {
                kind: Kind::Long,
                places: vec![source.whole()],
                name: None,
                lines: size - LONG,
            });
        }
    }
    let unused = unused::find(&sources, files);
    sum.unused = unused.len();
    sum.dead = unused.iter().map(|f| f.lines).sum();
    finds.extend(unused);
    let doubles = doubles::find(&sources);
    sum.doubled = doubles.iter().map(|f| f.lines).sum();
    finds.extend(doubles);
    finds.sort_by_key(|f| (f.kind, std::cmp::Reverse(f.lines)));
    Health { sum, finds }
}

/// Misst den Stand `commit`.
pub fn measure_at(repo: &Repo, commit: &str) -> Result<Health, GitError> {
    Ok(measure(&repo.texts_at(commit, source::counts)?))
}

/// Für die Anzeige: von jeder Art nur die größten Funde.
pub fn shortened(mut health: Health) -> Health {
    for kind in [Kind::Unused, Kind::Double, Kind::Long] {
        let mut left = SHOWN;
        health.finds.retain(|f| {
            f.kind != kind || {
                let keep = left > 0;
                left = left.saturating_sub(1);
                keep
            }
        });
    }
    health
}

/// Wie es vor einem, zwei, … Monaten stand, Ältestes zuerst, ohne den Stand
/// `commit` selbst. Kommt aus Git und braucht keine frühere Messung.
pub fn past(repo: &Repo, commit: &str, now: i64) -> Result<Vec<Point>, GitError> {
    let times: Vec<i64> = (1..=MONTHS).map(|back| now - back * MONTH).collect();
    let mut commits = repo.commits_at(commit, &times)?;
    commits.dedup();
    commits.retain(|(id, _)| id != commit);
    commits
        .into_iter()
        .rev()
        .map(|(id, at)| {
            let sum = measure_at(repo, &id)?.sum;
            Ok(Point { at, sum })
        })
        .collect()
}
