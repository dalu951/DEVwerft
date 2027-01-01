//! Ein kleiner Aufräumversuch in einer Arbeitskopie. DEVwerft sucht den Fund
//! aus und urteilt am Ende, der Agent ändert nur. Im Zweifel wird verworfen:
//! Aufräumen eilt nie.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::source::{Source, measured};
use super::{Find, Health, Kind, Place, Sum, brief, measure_at};
use crate::automation::work::{Desk, ask, verify};
use crate::copies::{Copies, CopyError};
use crate::flow::{
    Agent, CheckKind, CheckOutcome, CheckResult, Checker, FlowError, failure_report,
};
use crate::git::{FileSince, GitError, Repo};
use crate::trial::{DIR, KEPT, Route, kept};
use crate::upgrade::muted;

/// Klein genug, um es in Ruhe anzusehen.
const MOST_FILES: usize = 10;
const MOST_LINES: usize = 600;
/// So viele Zeilen Unbenutztes und so viele Stellen auf einmal.
const UNUSED_LINES: usize = 200;
const UNUSED_PLACES: usize = 8;
/// Mehr Doppeltes auf einmal wäre kein kleiner Schritt.
const DOUBLE_LINES: usize = 200;
/// So viel soll aus einer langen Datei mindestens heraus.
pub(super) const MOVE: usize = 30;
/// Aufteilen braucht neue Importe.
const GLUE: usize = 15;
/// Einmal darf der Agent nachbessern.
const FIXES: usize = 1;

/// Was aufgeräumt werden soll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    pub finds: Vec<Find>,
    /// Messwerte, von denen es ausgeht.
    pub before: Sum,
}

impl Target {
    pub fn places(&self) -> Vec<Place> {
        self.finds.iter().flat_map(|f| f.places.clone()).collect()
    }

    /// Um so viele Zeilen muss der Ballast mindestens kleiner werden.
    fn goal(&self) -> usize {
        let lines: usize = self.finds.iter().map(|f| f.lines).sum();
        match self.kind {
            Kind::Unused | Kind::Double => lines.div_ceil(2),
            Kind::Long => lines.min(MOVE),
        }
    }
}

/// Sucht den nächsten Fund aus, das Ungefährlichste zuerst. `shelved` ruht.
pub fn choose(health: &Health, shelved: &[String]) -> Option<Target> {
    let open = |kind: Kind| {
        health
            .finds
            .iter()
            .filter(move |f| f.kind == kind && !shelved.contains(&f.key()))
    };
    let mut room = UNUSED_LINES;
    let unused: Vec<Find> = open(Kind::Unused)
        .filter(|f| {
            let fits = f.lines <= room;
            room -= if fits { f.lines } else { 0 };
            fits
        })
        .take(UNUSED_PLACES)
        .cloned()
        .collect();
    let (kind, finds) = if !unused.is_empty() {
        (Kind::Unused, unused)
    } else if let Some(double) = open(Kind::Double).find(|f| f.lines <= DOUBLE_LINES) {
        (Kind::Double, vec![double.clone()])
    } else {
        (Kind::Long, vec![open(Kind::Long).next()?.clone()])
    };
    Some(Target {
        kind,
        finds,
        before: health.sum,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    /// Pakete einspielen und nachsehen, ob vorher alles läuft.
    Baseline,
    Changing,
    Checking,
}

/// Spielt Klickwege im Browser nach und nennt die Funktionen, die nicht
/// klappten. Ein Fehler heißt: Hier ließ sich nichts nachspielen.
pub type Play<'a> = dyn Fn(&Path, &[Route]) -> std::result::Result<Vec<String>, String> + 'a;

/// Womit gearbeitet wird.
pub struct Kit<'a> {
    pub agent: &'a mut dyn Agent,
    pub checker: &'a dyn Checker,
    pub play: &'a Play<'a>,
    pub cancel: &'a AtomicBool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Result {
    /// Einfacher geworden, alles läuft noch. Gesichert in der Arbeitskopie.
    Done {
        after: Sum,
        report: String,
    },
    Dropped(String),
}

/// Räumt auf. `Err` heißt, dass es gar nicht zu einem Urteil kam.
pub fn tidy(
    desk: &Desk<'_>,
    copies: &Copies,
    repo: &Repo,
    target: &Target,
    kit: &mut Kit<'_>,
    on: &mut dyn FnMut(Stage),
) -> std::result::Result<Result, FlowError> {
    on(Stage::Baseline);
    let routes = kept(&desk.path).map_err(FlowError::Workspace)?;
    let green = baseline(desk, kit, &routes)?;
    let mut order = desk.brief(brief::order(target));
    let mut fixes = 0;
    loop {
        on(Stage::Changing);
        let report = ask(kit.agent, order, false, kit.cancel)?;
        on(Stage::Checking);
        match judge(desk, copies, repo, target, kit, &routes, &green)? {
            Verdict::Good(after) => return Ok(Result::Done { after, report }),
            Verdict::Bad { reason, .. } if fixes == FIXES => return Ok(Result::Dropped(reason)),
            Verdict::Bad { hint, .. } => {
                fixes += 1;
                order = brief::again(&hint);
            }
        }
    }
}

/// Prüft den Stand vorher und nennt die grünen Prüfungen. Ohne Tests oder
/// Klickwege ließe sich danach nicht sagen, ob noch alles geht.
fn baseline(
    desk: &Desk<'_>,
    kit: &Kit<'_>,
    routes: &[Route],
) -> std::result::Result<Vec<String>, FlowError> {
    let now = verify(desk, &[], true, kit.checker, kit.cancel)?;
    let checks = kit.checker.checks();
    let of_kind = |name: &str, kind| checks.iter().any(|c| c.name == name && c.kind == kind);
    if let Some(red) = now
        .failures
        .iter()
        .find(|f| !of_kind(&f.name, CheckKind::Lint))
    {
        return Err(FlowError::Workspace(format!(
            "Schon vor dem Aufräumen ist eine Prüfung rot: {}",
            red.name
        )));
    }
    let green: Vec<String> = now
        .notes
        .into_iter()
        .filter(|n| n.outcome == CheckOutcome::Passed)
        .map(|n| n.name)
        .collect();
    let tested = green.iter().any(|name| of_kind(name, CheckKind::Test));
    if !routes.is_empty() {
        let failed = replay(desk, kit, routes)?;
        if !failed.is_empty() {
            return Err(FlowError::Workspace(format!(
                "Schon vor dem Aufräumen klappt im Browser nicht alles: {}",
                failed.join(", ")
            )));
        }
    }
    if !tested && routes.is_empty() {
        return Err(FlowError::Workspace(
            "Ohne laufende Tests zeigt niemand, ob nach dem Aufräumen noch alles geht.".into(),
        ));
    }
    Ok(green)
}

fn replay(
    desk: &Desk<'_>,
    kit: &Kit<'_>,
    routes: &[Route],
) -> std::result::Result<Vec<String>, FlowError> {
    let result = (kit.play)(&desk.path, routes);
    // Bilder des Besuchs gehören nicht zur Arbeit.
    let _ = fs::remove_dir_all(desk.path.join(DIR));
    going(kit.cancel)?;
    result.map_err(FlowError::Workspace)
}

fn going(cancel: &AtomicBool) -> std::result::Result<(), FlowError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(FlowError::Cancelled);
    }
    Ok(())
}

enum Verdict {
    Good(Sum),
    /// `reason` für den Menschen, `hint` für den Agenten.
    Bad {
        reason: String,
        hint: String,
    },
}

fn bad(reason: impl Into<String>, hint: impl Into<String>) -> Verdict {
    Verdict::Bad {
        reason: reason.into(),
        hint: hint.into(),
    }
}

fn workspace(err: impl std::fmt::Display) -> FlowError {
    FlowError::Workspace(err.to_string())
}

/// Erst was sich ohne fremden Code beurteilen lässt, dann die Prüfungen, zuletzt
/// der Browser.
fn judge(
    desk: &Desk<'_>,
    copies: &Copies,
    repo: &Repo,
    target: &Target,
    kit: &Kit<'_>,
    routes: &[Route],
    green: &[String],
) -> std::result::Result<Verdict, FlowError> {
    let start = desk.start().unwrap_or_default().to_string();
    let copy = Repo::open(&desk.path).map_err(workspace)?;
    let aside = desk.aside();
    let mut files = copy.since(&start).map_err(workspace)?;
    files.retain(|f| !aside.contains(&f.path));
    if files.is_empty() {
        return Ok(bad(
            "Der Agent hat nichts geändert.",
            "You did not change any file.",
        ));
    }
    if let Some(verdict) = out_of_bounds(&desk.path, &files) {
        return Ok(verdict);
    }
    match copies.commit(repo, desk.name(), title(target.kind), &aside) {
        Ok(_) => {}
        Err(CopyError::Git(GitError::Hook { hook, reason })) => {
            return Ok(bad(
                format!("Der Hook „{hook}“ hat den Commit abgelehnt."),
                format!("The project's {hook} hook rejected the commit:\n{reason}"),
            ));
        }
        Err(err) => return Err(workspace(err)),
    }
    let now = copy.commit_named("HEAD").map_err(workspace)?;
    let after = measure_at(&copy, &now).map_err(workspace)?.sum;
    if let Err((reason, hint)) = simpler(&target.before, &after, target) {
        return Ok(bad(reason, hint));
    }

    let paths: Vec<String> = files.into_iter().map(|f| f.path).collect();
    let checked = verify(desk, &paths, true, kit.checker, kit.cancel)?;
    if !checked.secrets.is_empty() {
        return Ok(bad(
            "In der Änderung steht etwas, das wie Zugangsdaten aussieht.",
            format!(
                "This looks like credentials: {}",
                checked.secrets.join(", ")
            ),
        ));
    }
    // Was schon vorher rot war, hält nicht auf. Dass etwas nicht mehr läuft, schon.
    let known: Vec<String> = kit.checker.checks().into_iter().map(|c| c.name).collect();
    let red: Vec<CheckResult> = checked
        .failures
        .into_iter()
        .filter(|f| green.contains(&f.name) || !known.contains(&f.name))
        .collect();
    let gone: Vec<&str> = green
        .iter()
        .filter(|name| {
            !checked
                .notes
                .iter()
                .any(|n| n.name == **name && n.outcome != CheckOutcome::Unavailable)
        })
        .map(String::as_str)
        .collect();
    if !red.is_empty() || !gone.is_empty() {
        let mut names: Vec<&str> = red.iter().map(|r| r.name.as_str()).collect();
        names.extend(&gone);
        return Ok(bad(
            format!(
                "Nach dem Aufräumen klappen Prüfungen nicht mehr: {}",
                names.join(", ")
            ),
            format!(
                "These checks passed before and must pass again: {}\n\n{}",
                names.join(", "),
                failure_report(&red)
            ),
        ));
    }
    if !routes.is_empty() {
        let failed = replay(desk, kit, routes)?;
        if !failed.is_empty() {
            let failed = failed.join(", ");
            return Ok(bad(
                format!("Nach dem Aufräumen klappt im Browser nicht mehr alles: {failed}"),
                format!("These features no longer work in the browser: {failed}"),
            ));
        }
    }
    Ok(Verdict::Good(after))
}

/// Tests, Einstellungen, Klickwege und alles andere, was kein Quellcode ist,
/// bleiben, wie sie sind.
fn out_of_bounds(root: &Path, files: &[FileSince]) -> Option<Verdict> {
    let foreign: Vec<&str> = files
        .iter()
        .map(|f| f.path.as_str())
        .filter(|path| *path == KEPT || !measured(path))
        .collect();
    if !foreign.is_empty() {
        let list = foreign.join(", ");
        return Some(bad(
            format!("Der Agent hat Tests oder andere Dateien geändert, die bleiben müssen: {list}"),
            format!(
                "Restore these files exactly as they were (delete them if they are new): {list}. \
                 Tests, settings, data and documentation must not change."
            ),
        ));
    }
    // Sonst fiele die Datei aus der Messung, und der Code wäre scheinbar kürzer.
    let hidden: Vec<&str> = files
        .iter()
        .filter(|f| match (&f.before, &f.after) {
            (_, None) => root.join(&f.path).symlink_metadata().is_ok(),
            (Some(old), Some(new)) => {
                Source::read(&f.path, new).is_none() && Source::read(&f.path, old).is_some()
            }
            (None, Some(new)) => Source::read(&f.path, new).is_none(),
        })
        .map(|f| f.path.as_str())
        .collect();
    if !hidden.is_empty() {
        let list = hidden.join(", ");
        return Some(bad(
            format!("Danach ist Code für Menschen nicht mehr lesbar: {list}"),
            format!(
                "Write ordinary, readable source files, without generated-code markers and \
                 without extremely long lines: {list}"
            ),
        ));
    }
    let muted = muted(files);
    if !muted.is_empty() {
        let places: Vec<String> = muted
            .iter()
            .map(|h| format!("{}:{}", h.path, h.line))
            .collect();
        let list = places.join(", ");
        return Some(bad(
            format!("Der Agent hat eine Prüfung stummgeschaltet: {list}"),
            format!("Do not silence the type checker or the linter: {list}"),
        ));
    }
    let count = |text: &Option<String>| text.as_deref().map_or(0, |t| t.lines().count());
    let changed: usize = files
        .iter()
        .map(|f| {
            let kept = count(&f.after).saturating_sub(f.added.len());
            f.added.len() + count(&f.before).saturating_sub(kept)
        })
        .sum();
    (files.len() > MOST_FILES || changed > MOST_LINES).then(|| {
        bad(
            "Die Änderung ist für einen kleinen Schritt zu groß.",
            format!(
                "The change is too big. Touch at most {MOST_FILES} files and {MOST_LINES} \
                 added and removed lines. Undo a part of it."
            ),
        )
    })
}

/// Ist der Code messbar einfacher? Nur woanders hinschieben zählt nicht.
fn simpler(
    before: &Sum,
    after: &Sum,
    target: &Target,
) -> std::result::Result<(), (String, String)> {
    let worse = [
        ("unused code", before.dead, after.dead),
        ("duplicated lines", before.doubled, after.doubled),
        ("lines in overlong files", before.excess, after.excess),
        ("branches", before.branches, after.branches),
    ];
    let reasons = [
        "Danach gäbe es mehr unbenutzten Code als vorher.",
        "Danach stünde mehr Code doppelt da als vorher.",
        "Danach wären lange Dateien noch länger als vorher.",
        "Danach wäre der Code verwickelter als vorher.",
    ];
    if let Some((reason, (what, old, new))) = reasons
        .into_iter()
        .zip(worse)
        .find(|(_, (_, old, new))| new > old)
    {
        return Err((
            reason.into(),
            format!("The code did not get simpler: {what} went from {old} to {new}."),
        ));
    }
    let won = before.ballast() - after.ballast();
    if won < target.goal() {
        return Err((
            "Der Code wurde nicht messbar einfacher.".into(),
            format!(
                "The cleanup is not finished: only {won} lines are solved, at least {} are needed.",
                target.goal()
            ),
        ));
    }
    let allowed = match target.kind {
        Kind::Unused | Kind::Double => before.lines.saturating_sub(1),
        Kind::Long => before.lines + GLUE,
    };
    if after.lines > allowed {
        return Err((
            format!(
                "Der Code wurde nicht kürzer: vorher {} Zeilen, nachher {}.",
                before.lines, after.lines
            ),
            format!(
                "The project has {} lines of code now, it must have at most {allowed}.",
                after.lines
            ),
        ));
    }
    Ok(())
}

pub(super) fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Unused => "refactor: Unbenutzten Code entfernen",
        Kind::Double => "refactor: Doppelten Code zusammenfassen",
        Kind::Long => "refactor: Lange Datei aufteilen",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(kind: Kind, lines: usize) -> Target {
        let place = Place {
            path: "a.ts".into(),
            from: 1,
            to: 2,
        };
        Target {
            kind,
            finds: vec![Find {
                kind,
                places: vec![place],
                name: None,
                lines,
            }],
            before: Sum::default(),
        }
    }

    #[test]
    fn verschieben_und_verstecken_gilt_nicht_als_einfacher() {
        let before = Sum {
            lines: 1000,
            excess: 100,
            doubled: 20,
            dead: 10,
            branches: 50,
            ..Sum::default()
        };
        let long = target(Kind::Long, 100);
        let split = Sum {
            excess: 60,
            lines: 1010,
            ..before
        };
        assert_eq!(simpler(&before, &split, &long), Ok(()));
        for bad in [
            before,
            Sum {
                excess: 80,
                ..before
            },
            Sum {
                lines: 1016,
                ..split
            },
            Sum {
                doubled: 21,
                ..split
            },
            Sum {
                branches: 51,
                ..split
            },
        ] {
            assert!(simpler(&before, &bad, &long).is_err(), "{bad:?}");
        }
        let double = target(Kind::Double, 20);
        let merged = Sum {
            doubled: 0,
            lines: 985,
            ..before
        };
        assert_eq!(simpler(&before, &merged, &double), Ok(()));
        assert!(
            simpler(
                &before,
                &Sum {
                    lines: 1000,
                    ..merged
                },
                &double
            )
            .is_err()
        );
    }
}
