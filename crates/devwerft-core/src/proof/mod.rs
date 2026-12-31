//! Testen die Tests wirklich etwas (ADR-0083)?
//!
//! Zwei Stufen: [`watch`] vergleicht Tests vorher und nachher und meldet
//! gelöschte, abgeschaltete und nie gelaufene, ohne Code auszuführen. [`prove`]
//! baut auf Wunsch kleine Fehler in die geänderten Zeilen ein und sieht nach, ob
//! ein Test sie bemerkt.
//!
//! Die Fehler landen nie im Projekt. Es gibt dafür eine Kopie in einem eigenen
//! Ordner ([`crate::git`], `Stage`), und nur dorthin schreibt [`Bench`]. Ein
//! Absturz kann deshalb höchstens die Kopie zurücklassen.

mod brief;
mod cases;
pub(crate) mod code;
mod count;
mod cover;
mod mutate;
mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub(crate) use brief::losses;
pub use brief::{brief, strengthen};
pub use cases::Case;
pub use count::Count;
pub(crate) use count::count;
pub(crate) use watch::none_ran;
pub use watch::{Alarm, AlarmKind, TestFile, compare, describe, describe_de, inventory};

use crate::care::DirRunner;
use crate::ciwatch::log_excerpt;
use crate::copies::program_in;
use crate::ecc::{CommandOutput, RunError};
use crate::flow::{Check, CheckKind, CheckOutcome, Checker, SystemChecker, detect_checks};
use crate::git::{Base, FileSince, GitError, Repo, Stage};
use mutate::Swap;
pub(crate) use mutate::is_source;

/// Mehr Fehler versucht ein Lauf nicht, auch wenn noch Zeit wäre.
const MAX_FAULTS: usize = 40;
const MAX_OUTPUT: usize = 4000;
/// So lange darf ein Testlauf mit eingebautem Fehler mindestens dauern.
const LEAST: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum ProofError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Activity {
    Copying,
    SettingUp,
    /// Die Tests laufen einmal ohne Fehler.
    Baseline,
    Coverage,
    Trying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Ein Test wurde rot, so soll es sein.
    Caught,
    /// Alle Tests blieben grün.
    Survived,
    /// Der Code ließ sich mit dem Fehler nicht übersetzen. Sagt nichts aus.
    Unusable,
}

/// Ein eingebauter Fehler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    /// Pfad im Projekt.
    pub path: String,
    pub line: u32,
    /// Die Zeile, wie sie ist, und wie sie mit dem Fehler aussah.
    pub before: String,
    pub after: String,
    pub verdict: Verdict,
}

/// Geänderte Zeilen, die kein Test ausführt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub path: String,
    pub ranges: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    /// Geänderte Zeilen mit Code.
    pub lines: usize,
    pub covered: usize,
    pub gaps: Vec<Gap>,
}

/// Warum sich nichts ausprobieren ließ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Setup,
    /// Das Testprogramm fehlt auf diesem Rechner.
    Missing,
    /// Schon ohne eingebauten Fehler ist ein Test rot.
    Red,
    NoneRan,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum Outcome {
    /// `left` mögliche Fehler kamen aus Zeitgründen nicht dran.
    Done {
        left: usize,
    },
    /// Es gibt keine geänderten Zeilen, in die ein Fehler passt.
    Nothing,
    /// Das Projekt hat keinen Testlauf, den DEVwerft kennt.
    NoTests,
    Unusable {
        reason: Reason,
        output: String,
    },
    Stopped,
}

/// Stand der Probe, für die Anzeige.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofState {
    pub activity: Option<Activity>,
    /// So viele Fehler sind vorgesehen.
    pub planned: usize,
    pub faults: Vec<Fault>,
    /// Fehlt, wenn sich hier nichts messen ließ.
    pub coverage: Option<Coverage>,
    pub outcome: Option<Outcome>,
}

impl ProofState {
    /// Bemerkte und alle Fehler, die etwas aussagen. `None`, wenn keiner lief.
    pub fn score(&self) -> Option<(usize, usize)> {
        let caught = self
            .faults
            .iter()
            .filter(|f| f.verdict == Verdict::Caught)
            .count();
        let all = caught + self.survivors().count();
        (all > 0).then_some((caught, all))
    }

    pub fn survivors(&self) -> impl Iterator<Item = &Fault> {
        self.faults
            .iter()
            .filter(|f| f.verdict == Verdict::Survived)
    }
}

/// Woran die Probe gerade arbeitet, für die Anzeige im Ablauf.
pub(crate) fn activity_text(state: &ProofState) -> String {
    match state.activity {
        None => "beendet".into(),
        Some(Activity::Copying) => "legt eine Kopie an".into(),
        Some(Activity::SettingUp) => "richtet die Kopie ein".into(),
        Some(Activity::Baseline) => "lässt die Tests einmal laufen".into(),
        Some(Activity::Coverage) => "misst die Abdeckung".into(),
        Some(Activity::Trying) => format!(
            "baut Fehler {} von {} ein",
            (state.faults.len() + 1).min(state.planned),
            state.planned
        ),
    }
}

/// Was ohne einen Testlauf zu sehen ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Look {
    pub alarms: Vec<Alarm>,
    pub base: Base,
    /// Es gibt geänderte Zeilen, in die ein Fehler passen könnte.
    pub testable: bool,
}

/// Vergleicht die Tests mit dem Beginn der jetzigen Arbeit. `None` ohne ersten
/// Commit, dann gibt es kein Vorher.
pub fn look(repo: &Repo, project: &Path) -> Result<Option<Look>, GitError> {
    let Some(base) = repo.work_base()? else {
        return Ok(None);
    };
    let files = repo.since(&base.commit)?;
    let (before, after) = inventory(&files);
    Ok(Some(Look {
        alarms: compare(&before, &after),
        testable: !changed_sources(files, &prefix(repo, project)?).is_empty(),
        base,
    }))
}

/// Pfad des Projekts im Repository, mit Schrägstrich am Ende oder leer.
fn prefix(repo: &Repo, project: &Path) -> Result<String, GitError> {
    let inside = repo.path_from(project, "x")?;
    Ok(inside.strip_suffix('x').unwrap_or_default().to_string())
}

/// Was eine Probe braucht.
pub struct Bench<'a, R: DirRunner> {
    pub repo: &'a Repo,
    /// Ordner des Projekts, vielleicht ein Unterordner des Repositorys.
    pub project: &'a Path,
    /// Eigener Ordner für die Kopie. Er wird vorher und nachher geleert.
    pub place: &'a Path,
    /// Commit, seit dem geänderte Zeilen zählen.
    pub base: &'a str,
    /// Befehle, die die Kopie startklar machen.
    pub setup: Vec<Vec<String>>,
    /// Führt Programme mit dieser Zeitgrenze aus.
    pub runner: &'a dyn Fn(Duration) -> R,
    /// Zeitgrenze für einen einzelnen Testlauf.
    pub limit: Duration,
    /// Zeitgrenze für die ganze Probe.
    pub budget: Duration,
    pub cancel: &'a AtomicBool,
}

/// Eine Quelldatei mit geänderten Zeilen.
struct Source {
    /// Pfad im Projekt.
    path: String,
    text: String,
    lines: Vec<u32>,
    /// Welche Prüfung sie abdeckt.
    check: usize,
}

/// Baut nacheinander kleine Fehler ein und lässt die Tests laufen.
pub fn prove<R: DirRunner>(
    bench: &Bench<'_, R>,
    on: &mut dyn FnMut(&ProofState),
) -> Result<ProofState, ProofError> {
    let mut run = Run {
        bench,
        state: ProofState::default(),
        on,
        end: Instant::now() + bench.budget,
    };
    let outcome = match run.steps() {
        Ok(outcome) | Err(Stop::Early(outcome)) => outcome,
        Err(Stop::Failed(err)) => return Err(err),
    };
    run.state.activity = None;
    run.state.outcome = Some(outcome);
    (run.on)(&run.state);
    Ok(run.state)
}

enum Stop {
    Early(Outcome),
    Failed(ProofError),
}

impl<E: Into<ProofError>> From<E> for Stop {
    fn from(err: E) -> Self {
        Stop::Failed(err.into())
    }
}

fn unusable(reason: Reason, output: &str) -> Stop {
    Stop::Early(Outcome::Unusable {
        reason,
        output: log_excerpt(output.trim(), MAX_OUTPUT),
    })
}

struct Run<'a, R: DirRunner> {
    bench: &'a Bench<'a, R>,
    state: ProofState,
    on: &'a mut dyn FnMut(&ProofState),
    end: Instant,
}

impl<R: DirRunner> Run<'_, R> {
    fn begin(&mut self, activity: Activity) -> Result<(), Stop> {
        self.stopped()?;
        self.state.activity = Some(activity);
        (self.on)(&self.state);
        Ok(())
    }

    fn stopped(&self) -> Result<(), Stop> {
        if self.bench.cancel.load(Ordering::Relaxed) {
            Err(Stop::Early(Outcome::Stopped))
        } else {
            Ok(())
        }
    }

    /// Zeit, die ein einzelner Befehl noch hat.
    fn time(&self, wanted: Duration) -> Duration {
        let left = self.end.saturating_duration_since(Instant::now());
        wanted.min(left).max(Duration::from_secs(1))
    }

    fn launch(&self, dir: &Path, words: &[String]) -> Result<CommandOutput, RunError> {
        let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
        let program = program_in(dir, &words[0]);
        (self.bench.runner)(self.time(self.bench.limit)).run_in(dir, &program, &args)
    }

    fn steps(&mut self) -> Result<Outcome, Stop> {
        let bench = self.bench;
        let prefix = prefix(bench.repo, bench.project)?;
        let changed = changed_sources(bench.repo.since(bench.base)?, &prefix);
        if changed.is_empty() {
            return Ok(Outcome::Nothing);
        }

        self.begin(Activity::Copying)?;
        let stage = Stage::new(bench.place)?;
        bench.repo.mirror(&stage)?;
        let dir = stage.tree().join(&prefix);
        let tests = || -> Vec<Check> {
            detect_checks(&dir)
                .into_iter()
                .filter(|c| c.kind == CheckKind::Test)
                .collect()
        };
        let mut checks = tests();
        let sources: Vec<Source> = changed
            .into_iter()
            .filter_map(|(path, text, lines)| {
                Some(Source {
                    check: check_for(&checks, &dir, &path)?,
                    path,
                    text,
                    lines,
                })
            })
            .collect();
        if sources.is_empty() {
            return Ok(Outcome::NoTests);
        }

        if !bench.setup.is_empty() {
            self.begin(Activity::SettingUp)?;
            self.set_up(&dir)?;
            // Erst jetzt gibt es das Python des Projekts, die Reihenfolge bleibt.
            checks = tests();
        }
        let used: BTreeSet<usize> = sources.iter().map(|s| s.check).collect();
        self.begin(Activity::Baseline)?;
        let mut pace = BTreeMap::new();
        for &index in &used {
            pace.insert(index, self.baseline(&dir, &checks[index])?);
        }
        self.begin(Activity::Coverage)?;
        let mut covered = BTreeMap::new();
        for &index in &used {
            if let Some(lines) = self.measure(&checks[index]) {
                covered.insert(index, lines);
            }
            self.stopped()?;
        }
        let open = self.gaps(&dir, &checks, &sources, &covered);

        let queue = queue(&sources, &open);
        if queue.is_empty() {
            return Ok(Outcome::Done { left: 0 });
        }
        self.state.planned = queue.len().min(MAX_FAULTS);
        self.begin(Activity::Trying)?;
        for (done, (source, swap)) in queue.iter().enumerate() {
            if done >= MAX_FAULTS || Instant::now() >= self.end {
                return Ok(Outcome::Done {
                    left: queue.len() - done,
                });
            }
            let limit = (pace[&source.check] * 3).max(LEAST).min(bench.limit);
            // Reicht die Zeit nicht mehr, hieße jeder Abbruch „bemerkt“.
            if self.time(limit) < limit {
                return Ok(Outcome::Done {
                    left: queue.len() - done,
                });
            }
            let verdict = self.attempt(&stage, &dir, &checks[source.check], source, swap, limit)?;
            let (before, after) = swap.shown(&source.text);
            self.state.faults.push(Fault {
                path: source.path.clone(),
                line: swap.line,
                before,
                after,
                verdict,
            });
            (self.on)(&self.state);
        }
        Ok(Outcome::Done { left: 0 })
    }

    fn set_up(&self, dir: &Path) -> Result<(), Stop> {
        for words in self.bench.setup.iter().filter(|w| !w.is_empty()) {
            self.stopped()?;
            let result = self.launch(dir, words);
            self.stopped()?;
            match result {
                Ok(out) if out.success => {}
                Ok(out) => return Err(unusable(Reason::Setup, &all(&out))),
                Err(RunError::NotFound(program)) => {
                    return Err(unusable(Reason::Missing, &missing(&program)));
                }
                Err(RunError::Io(text)) => return Err(unusable(Reason::Setup, &text)),
                Err(RunError::TimedOut(text)) => return Err(unusable(Reason::TimedOut, &text)),
            }
        }
        Ok(())
    }

    /// Die Tests müssen ohne Fehler grün sein. Sonst bewiese Rot nichts.
    fn baseline(&self, dir: &Path, check: &Check) -> Result<Duration, Stop> {
        let started = Instant::now();
        let runner = (self.bench.runner)(self.time(self.bench.limit));
        let result = SystemChecker::new(dir, runner).run(check);
        self.stopped()?;
        match result.outcome {
            CheckOutcome::Passed if result.count.is_some_and(|c| c.ran == 0) => {
                Err(unusable(Reason::NoneRan, &result.output))
            }
            CheckOutcome::Passed => Ok(started.elapsed()),
            CheckOutcome::Failed => Err(unusable(Reason::Red, &result.output)),
            CheckOutcome::Unavailable => Err(unusable(Reason::Missing, &result.output)),
            CheckOutcome::TimedOut => Err(unusable(Reason::TimedOut, &result.output)),
        }
    }

    fn measure(&self, check: &Check) -> Option<cover::Lines> {
        let plan = cover::plan(check)?;
        cover::prepare(&check.dir).ok()?;
        for words in &plan.commands {
            // Ob ein Mindestwert verfehlt ist, zählt hier nicht.
            self.launch(&check.dir, words).ok()?;
        }
        cover::read(&plan, &check.dir)
    }

    /// Hält die Abdeckung fest und liefert die nicht ausgeführten Zeilen je Datei.
    fn gaps(
        &mut self,
        dir: &Path,
        checks: &[Check],
        sources: &[Source],
        measured: &BTreeMap<usize, cover::Lines>,
    ) -> BTreeMap<String, BTreeSet<u32>> {
        let mut open = BTreeMap::new();
        let mut coverage = Coverage::default();
        for source in sources {
            let Some(lines) = measured.get(&source.check) else {
                continue;
            };
            let below = relative(&checks[source.check].dir, dir, &source.path);
            let code = mutate::code_lines(&source.path, &source.text, &source.lines);
            let missed: BTreeSet<u32> = match lines.get(&below) {
                Some(seen) => code
                    .iter()
                    .copied()
                    .filter(|n| seen.get(n) == Some(&false))
                    .collect(),
                // Kein Test lädt diese Datei.
                None => code.iter().copied().collect(),
            };
            let counted = match lines.get(&below) {
                Some(seen) => code.iter().filter(|n| seen.contains_key(n)).count(),
                None => code.len(),
            };
            coverage.lines += counted;
            coverage.covered += counted - missed.len();
            if !missed.is_empty() {
                coverage.gaps.push(Gap {
                    path: source.path.clone(),
                    ranges: cover::ranges(&missed),
                });
                open.insert(source.path.clone(), missed);
            }
        }
        if !measured.is_empty() {
            self.state.coverage = Some(coverage);
        }
        open
    }

    fn attempt(
        &self,
        stage: &Stage,
        dir: &Path,
        check: &Check,
        source: &Source,
        swap: &Swap,
        limit: Duration,
    ) -> Result<Verdict, Stop> {
        let file = dir.join(&source.path);
        write_in(stage, &file, &swap.apply(&source.text))?;
        let args: Vec<&str> = check.args.iter().map(String::as_str).collect();
        let result = (self.bench.runner)(limit).run_in(&check.dir, &check.program, &args);
        write_in(stage, &file, &source.text)?;
        self.stopped()?;
        Ok(match result {
            Ok(out) if out.success => Verdict::Survived,
            Ok(out) if does_not_build(&all(&out)) => Verdict::Unusable,
            // Eine Endlosschleife fällt jedem auf, der die Tests startet.
            Ok(_) | Err(RunError::TimedOut(_)) => Verdict::Caught,
            Err(RunError::NotFound(program)) => {
                return Err(unusable(Reason::Missing, &missing(&program)));
            }
            Err(RunError::Io(text)) => return Err(unusable(Reason::Missing, &text)),
        })
    }
}

/// Schreibt nur innerhalb der Kopie, auch wenn ein Verweis darin hinausführt.
/// Das ist die Zusage, dass kein Fehler im Projekt landet.
fn write_in(stage: &Stage, file: &Path, text: &str) -> Result<(), std::io::Error> {
    let real = dunce::canonicalize(file)?;
    if !real.starts_with(dunce::canonicalize(stage.tree())?) {
        return Err(std::io::Error::other(format!(
            "{} liegt nicht in der Kopie",
            file.display()
        )));
    }
    fs::write(&real, text)?;
    // Python erkennt geänderte Dateien an Größe und Sekunde. Zwei Fehler in einer
    // Sekunde liefen sonst mit demselben übersetzten Stand.
    if real.extension().is_some_and(|e| e == "py")
        && let Some(cache) = real.parent().map(|dir| dir.join("__pycache__"))
        && cache.symlink_metadata().is_ok_and(|m| m.is_dir())
    {
        fs::remove_dir_all(cache)?;
    }
    Ok(())
}

fn all(out: &CommandOutput) -> String {
    format!("{}\n{}", out.stdout.trim(), out.stderr.trim())
}

fn missing(program: &str) -> String {
    format!("{program} ist nicht installiert oder nicht im PATH.")
}

fn does_not_build(output: &str) -> bool {
    ["could not compile", "[build failed]", "[setup failed]"]
        .iter()
        .any(|text| output.contains(text))
}

/// Geänderte Quelldateien im Projekt: Pfad, Text und Zeilen.
fn changed_sources(files: Vec<FileSince>, prefix: &str) -> Vec<(String, String, Vec<u32>)> {
    files
        .into_iter()
        .filter_map(|file| {
            let path = file.path.strip_prefix(prefix)?.to_string();
            let text = file.after?;
            let lines = mutate::code_lines(&path, &text, &file.added);
            (mutate::is_source(&path) && !lines.is_empty()).then_some((path, text, lines))
        })
        .collect()
}

/// Der Testlauf, der zu einer Datei gehört: passende Sprache, nächster Ordner.
fn check_for(checks: &[Check], root: &Path, path: &str) -> Option<usize> {
    let language = code::Language::of(path)?;
    let file: PathBuf = root.join(path);
    checks
        .iter()
        .enumerate()
        .filter(|(_, check)| {
            let fits = match check.program.as_str() {
                "cargo" => language == code::Language::Rust,
                "go" => language == code::Language::Go,
                "python" | "python3" => language == code::Language::Python,
                _ => language == code::Language::Script,
            };
            fits && file.starts_with(&check.dir)
        })
        .max_by_key(|(_, check)| check.dir.components().count())
        .map(|(index, _)| index)
}

fn relative(check: &Path, root: &Path, path: &str) -> String {
    let file = root.join(path);
    file.strip_prefix(check)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string())
}

/// Reihum aus jeder Datei, damit eine große nicht alle Zeit verbraucht. Zeilen
/// ohne Test bleiben aus: Dass dort nichts auffällt, steht schon fest.
fn queue<'a>(
    sources: &'a [Source],
    open: &BTreeMap<String, BTreeSet<u32>>,
) -> Vec<(&'a Source, Swap)> {
    let mut ranked: Vec<(usize, &Source, Swap)> = Vec::new();
    for source in sources {
        let missed = open.get(&source.path);
        let lines: Vec<u32> = source
            .lines
            .iter()
            .copied()
            .filter(|n| !missed.is_some_and(|m| m.contains(n)))
            .collect();
        let swaps = mutate::swaps(&source.path, &source.text, &lines);
        ranked.extend(
            swaps
                .into_iter()
                .enumerate()
                .map(|(rank, swap)| (rank, source, swap)),
        );
    }
    ranked.sort_by_key(|(rank, ..)| *rank);
    ranked.into_iter().map(|(_, s, swap)| (s, swap)).collect()
}
