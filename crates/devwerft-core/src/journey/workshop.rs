//! Die echte Mannschaft hinter dem Weg: Agent, Git und Prüfungen. Jede Arbeit
//! läuft auf einem eigenen Branch; auf den Hauptstand kommt nur, was alle
//! Prüfungen bestanden hat.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::NaiveDate;
use serde::Serialize;

use super::annex::Annex;
use super::draft::{DraftFile, Notebook, reopen};
use super::drive::{Crew, Inspection, MAX_ATTEMPTS, Problem};
use super::effort::Estimate;
use super::keys::{self, Keys, ProductKey};
use super::mending::{self, FaultTask, Mending};
use super::model::{Journey, StuckTask, TaskRef};
use super::picture::{self, ProductPicture, Storage, language_name, parse_picture};
use super::rehearse::rehearse;
use super::report::{self, Facts, HOLE};
use super::rescue::dropped_with;
use super::runner::ReadyChecker;
use super::struggle::Way;
use super::thrift::{LightWork, Tandem, Thrift, simple};
use super::travel::{bring_file, repo_dir};
use super::trouble::{Trouble, classify};
use crate::care::{
    Cooldown, DepsError, DirRunner, Inspector, LockedPackage, PackageGate, Vulnerability,
    close_holes, commit_updates, detect_projects, find_secrets, git_command, scan_packages,
    scan_secrets,
};
use crate::ciwatch::{FailedCheck, FixTarget, Order, Repair, RepairEvent};
use crate::design;
use crate::diagnostics;
use crate::flow::PARKED;
use crate::flow::{
    Agent, AgentStep, CheckResult, Checker, Flow, FlowEvent, FlowLimits, GitWorkspace, Memory,
    Phase, Progress, RoadmapTask, TaskTracker,
};
use crate::foreign::{NOTICE, Source, fence};
use crate::forge::HttpClient;
use crate::git::{GitError, Repo};
use crate::harness::{Autonomy, HarnessKind};
use crate::preview::split;
use crate::process::HeldOutput;
use crate::project::{Block, add_block, node_is_enough};
use crate::publish::{inspect_access, packages_at};
use crate::research::{
    Knowledge, Research, ResearchEvent, ResearchReport, Subtask, parse_report, plan_into_roadmap,
};
use crate::roadmap::{self, Change, TaskStatus, next_tasks, store, task_blocked};
use crate::stranger::Audience;
use crate::takeover::{self, Found};
use crate::trial::{KEPT, Look, Report, Visit, picture_file};
use crate::upgrade::{Jump, Stage};
use crate::uptime::split_reports;
use crate::vault::{self, DATA, Vault};

/// Branches, die DEVwerft selbst anlegt und deshalb aufräumen darf.
const OWN_BRANCHES: [&str; 3] = ["roadmap/", "devwerft/", "pflege/"];

/// Ist das ein Branch, auf dem DEVwerft selbst noch arbeitet?
pub fn is_work_branch(name: &str) -> bool {
    OWN_BRANCHES.iter().any(|p| name.starts_with(p))
}

/// Von wo neue Arbeitskopien ausgehen: vom aktiven Branch, außer „Mein Produkt“
/// steht gerade auf einem Arbeitsbranch. Den gibt es nach der Übernahme nicht
/// mehr, deshalb zählt dann der Hauptstand `base`.
pub fn steady_branch(head: Option<String>, base: Option<String>) -> Option<String> {
    match (head, base) {
        (Some(head), Some(base)) if is_work_branch(&head) => Some(base),
        (head, _) => head,
    }
}

/// Der Hauptstand eines Projekts, das gerade auf einem Arbeitsbranch steht.
/// `None`, wenn sich das nicht eindeutig sagen lässt.
fn main_branch(repo: &Repo) -> Result<Option<String>, Trouble> {
    if let Some(name) = repo.default_branch().filter(|b| !is_work_branch(b)) {
        return Ok(Some(name));
    }
    let branches = repo.branches().map_err(failed)?;
    let mut own = branches
        .into_iter()
        .map(|b| b.name)
        .filter(|b| !is_work_branch(b));
    Ok(own.next().filter(|_| own.next().is_none()))
}

const REPAIR_BRANCH: &str = "devwerft/reparatur";
const CARE_BRANCH: &str = "pflege/bausteine";
const MAX_POLISH_TASKS: usize = 5;
/// Was nie in einen Commit gehört, auch wenn das Projekt es nicht ausschließt.
const EXCLUDES: [&str; 5] = [
    "node_modules/",
    "__pycache__/",
    ".venv/",
    "target/",
    ".pytest_cache/",
];

/// Regeln für jeden Auftrag, passend dazu, ob das Produkt einen Server hat.
fn quality(root: &Path, taken: bool) -> String {
    let server = Block::of(root).is_some();
    // Übernommenes behält seine Einstellungen in `.env`.
    let keys = if taken {
        String::new()
    } else {
        keys::rules(server)
    };
    let reach = if taken {
        "- Origin: the user brought this product along. Keep its framework, structure, look and \
connections to outside services; do not migrate or rewrite anything nobody asked for. It uses npm, \
never another package manager.\n\
- Real data: the connected services hold real entries of real people. Tests and scripts never talk \
to them, use stand-ins instead. Do not print, commit or change the values in `.env` files, and name \
new settings only in `.env.example`. If a change needs something at the outside service, such as a \
new table, add the file for it to the repository and say in README.md what the user has to do \
there."
    } else if server {
        "- Foundation: the repository already contains a tested web app with its own server and \
database; AGENTS.md describes it. Extend it and replace its example entries, never swap it for \
another framework, database or cloud service, and add packages only if there is no way around \
them. `npm start` must keep working without any configuration and with an empty database.\n\
- Real data: `data/` belongs to the user. Never open, change or delete anything in it; use another \
folder through `DATA_DIR` to try things out. A new migration has to keep every existing entry. \
DEVwerft runs it on a copy of the real data first and rejects the step if an entry gets lost."
    } else {
        "- Reach: whenever the idea allows it, build a web page that runs completely in the browser, \
without a server of its own, so it can be put online as plain files. `npm run build` (if there is \
one) writes them to `dist/`. Load files with relative addresses and use hash routes."
    };
    let kept = if root.join(KEPT).is_file() {
        format!(
            "\n- Features that already work: `{KEPT}` lists how a visitor uses them. DEVwerft plays \
             every route in a real browser afterwards. Each one has to keep working with the same \
             visible names, unless this step asks for a change of exactly that feature. Never edit \
             that file."
        )
    } else {
        String::new()
    };
    format!("{QUALITY}\n{reach}\n{keys}{kept}")
}

const QUALITY: &str = "\
Rules for this product:
- The user cannot program. Decide technical details yourself and never leave open questions.
- Security: validate every input, escape every output, no secrets in the code, no telemetry, \
only the data that is really needed. If several people share a database, nobody may read or \
change foreign entries: switch on row level security for every table, tie each policy to the owner \
of the row, keep all of it as SQL files in the repository (`supabase/migrations/` for Supabase), \
and let every server route check the login itself.
- Stability: handle errors with a message the user understands, never lose user data.
- Efficiency: few dependencies, small files, no needless work.
- Accessibility and design: DEVwerft measures the running pages. Everything clickable is a real \
button, link or form field with a name and a visible keyboard focus, pictures have a description, \
text has a contrast of at least 4.5:1 in light and dark mode, and it works on phone and desktop. \
Keep colours, fonts and spacing in one central place so the look can be changed at any time.
- README.md always describes the product as it is now, in plain words without jargon: what it \
can do, how to start it, and what does not work yet. The start command only reaches this \
computer. If the product is meant for a phone or for other people, say that it has to be put online \
first, in DEVwerft under „Mein Produkt“ with „Online stellen“.
- Every command in package.json or similar must exit on its own (no watch mode, no server) \
except the one that starts the product.";

/// Ein übernommener, geprüfter Stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub commit: String,
    pub summary: String,
    /// Wie sich ein kleineres Modell geschlagen hat, falls eines dabei war.
    pub light: Option<LightWork>,
}

/// Was die Oberfläche während der Arbeit miterlebt.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CrewEvent {
    /// Eine Aufgabe beginnt oder geht nach einer Unterbrechung weiter.
    Task {
        task: TaskRef,
        resumed: bool,
        /// Ein anderer Agent als der des Produkts arbeitet daran.
        by: Option<HarnessKind>,
    },
    /// Schritt im geführten Ablauf dieser Aufgabe.
    Flow { event: FlowEvent },
    /// Eine große Umstellung ist so weit (ADR-0141).
    Overhaul { stage: Stage },
    /// Ein Arbeitsschritt des Agenten außerhalb einer Aufgabe.
    Activity { tool: String, detail: String },
}

type FindVulnerabilities<'a> = dyn Fn(&[LockedPackage]) -> Result<Vec<Vulnerability>, String> + 'a;

type FindLighter<'a> =
    dyn Fn(HarnessKind, Autonomy, Option<&str>) -> Option<(String, Box<dyn Agent>)> + 'a;

type ShowProduct<'a> = dyn Fn(&Look<'_>) -> Visit + 'a;

/// Alles, was die Werkstatt von außen braucht.
pub struct Supplies<'a> {
    pub agent: &'a dyn Fn(Autonomy) -> Box<dyn Agent>,
    /// Ein anderer Agent als der des Produkts (ADR-0112, ADR-0120). Fehler, wenn
    /// er nicht bereitsteht.
    pub helper: &'a dyn Fn(HarnessKind, Autonomy) -> Result<Box<dyn Agent>, String>,
    /// Ein kleineres Modell desselben Agenten für einfache Schritte (ADR-0137),
    /// passend zum Namen des starken. `None`, wenn es keines gibt oder der Mensch
    /// selbst ein Modell gewählt hat.
    pub light: &'a FindLighter<'a>,
    pub knowledge: Option<&'a dyn Knowledge>,
    /// Sucht bekannte Schwachstellen. Ohne Netz ein Fehler, dann entfällt sie.
    pub vulnerabilities: &'a FindVulnerabilities<'a>,
    /// Prüft neue Pakete, bevor ihr Code läuft (ADR-0052).
    pub packages: PackageRules<'a>,
    /// Fehler, wenn das Budget aufgebraucht ist.
    pub budget: &'a dyn Fn() -> Result<(), String>,
    /// Schätzung für den Bau und bisherige Kosten in Cent (ADR-0111).
    pub forecast: &'a dyn Fn(&Journey) -> Option<Estimate>,
    pub spent: &'a dyn Fn(&Journey) -> Option<u64>,
    pub today: &'a dyn Fn() -> NaiveDate,
    /// Kopien der Daten, außerhalb der Reichweite des Agenten (ADR-0069).
    pub vault: Vault,
    /// Wo die angefangene Aufgabe steht (siehe [`super::draft_file`]), ebenfalls
    /// außerhalb der Reichweite des Agenten.
    pub draft: PathBuf,
    /// Öffnet das fertige Produkt im Browser (ADR-0063). `None` lässt den
    /// Probelauf aus.
    pub show: Option<&'a ShowProduct<'a>>,
    /// Zugangsschlüssel des Produkts (ADR-0129), nie ihre Werte.
    pub keys: Option<&'a dyn Keys>,
    /// Platz für große Umstellungen (ADR-0141). `None`: Es gibt keine.
    pub annex: Option<Annex<'a>>,
    pub cancel: &'a Arc<AtomicBool>,
}

/// Womit neue Pakete geprüft werden.
#[derive(Clone, Copy)]
pub struct PackageRules<'a> {
    pub http: &'a (dyn HttpClient + Sync),
    pub cooldown: Cooldown,
}

pub struct Workshop<'a, R: DirRunner + Clone> {
    pub(super) root: PathBuf,
    pub(super) runner: R,
    checker: ReadyChecker<'a, R>,
    pub(super) supplies: Supplies<'a>,
    pub(super) emit: &'a mut dyn FnMut(CrewEvent),
}

pub(super) fn failed(err: impl std::fmt::Display) -> Trouble {
    Trouble::Failed(err.to_string())
}

pub(super) fn git(root: &Path, args: &[&str]) -> Result<String, Trouble> {
    let out = git_command(root, None)
        .args(args)
        .held_output()
        .map_err(|e| failed(crate::toolbox::ToolboxError::not_started("git", &e)))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(failed(format!(
            "git {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

pub(crate) fn commit_all(repo: &Repo, message: &str) -> Result<Option<String>, Trouble> {
    let paths: Vec<String> = repo
        .status()
        .map_err(failed)?
        .into_iter()
        .map(|c| c.path)
        .collect();
    if paths.is_empty() {
        return Ok(None);
    }
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    repo.stage(&refs).map_err(failed)?;
    match repo.commit(message) {
        Ok(id) => Ok(Some(id)),
        Err(GitError::NothingToCommit) => Ok(None),
        Err(err) => Err(failed(err)),
    }
}

/// Macht einen Ordner bereit für den Weg: Repository, Autor, erster Commit.
/// Gibt den Branch zurück, auf dem das Produkt entsteht.
pub fn prepare(root: &Path) -> Result<String, String> {
    let work = || -> Result<String, Trouble> {
        let repo = match Repo::open(root) {
            Ok(repo) => {
                let top = repo.info().map_err(failed)?.root;
                let same = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
                // Ein Unterordner eines anderen Projekts würde dieses mitändern.
                if same(&top) != same(root) {
                    return Err(failed(format!(
                        "Der Ordner gehört zu einem anderen Projekt: {}",
                        top.display()
                    )));
                }
                repo
            }
            Err(_) => Repo::init(root).map_err(failed)?,
        };
        if git(root, &["config", "user.email"]).is_err()
            || git(root, &["config", "user.name"]).is_err()
        {
            repo.set_identity("DEVwerft", "devwerft@localhost")
                .map_err(failed)?;
        }
        exclude_generated(root)?;
        if repo.log(1).map_err(failed)?.is_empty() {
            guard_secrets(&repo, root)?;
            if commit_all(&repo, "chore: Projekt angelegt")?.is_none() {
                git(
                    root,
                    &["commit", "--allow-empty", "-m", "chore: Projekt angelegt"],
                )?;
            }
        }
        let head = repo.info().map_err(failed)?.head_branch.ok_or_else(|| {
            failed("Das Projekt steht auf einem alten Stand statt auf einem Branch.")
        })?;
        if !is_work_branch(&head) {
            return Ok(head);
        }
        // Etwa ein „Feature bauen“, das an einer Nutzungsgrenze steht.
        let base = main_branch(&repo)?.ok_or_else(|| {
            failed(format!(
                "Das Projekt steht auf dem Arbeitsbranch „{head}“. Wechsle unter „Git“ zuerst auf deinen Hauptbranch."
            ))
        })?;
        settle_repo(&repo, root, &base)?;
        Ok(base)
    };
    work().map_err(|t| t.to_string())
}

/// Erzeugte Ordner nur lokal ausschließen, ohne Dateien des Projekts zu ändern.
fn exclude_generated(root: &Path) -> Result<(), Trouble> {
    exclude(root, &EXCLUDES.map(String::from))
}

/// Trägt Muster in die lokale Ausschlussliste ein, was schon drinsteht, nicht doppelt.
pub(crate) fn exclude(root: &Path, patterns: &[String]) -> Result<(), Trouble> {
    let file = root.join(git(root, &["rev-parse", "--git-path", "info/exclude"])?);
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    let missing: Vec<&str> = patterns
        .iter()
        .map(String::as_str)
        .filter(|p| !text.lines().any(|l| l == *p))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&missing.join("\n"));
    text.push('\n');
    crate::storage::write_atomic(&file, text.as_bytes()).map_err(failed)
}

/// Dateien mit Zugangsdaten bleiben auf diesem Rechner: Sie liegen weiter im
/// Projekt, werden aber nie gesichert. Was schon zum gesicherten Stand gehört,
/// lässt sich so nicht heraushalten. Der Fehler sagt es, wenn das für alle gilt.
pub fn keep_local(root: &Path, files: &[String]) -> Result<(), String> {
    let known = Repo::open(root)
        .and_then(|repo| repo.tracked_files())
        .map_err(|e| e.to_string())?;
    let patterns: Vec<String> = files
        .iter()
        .filter(|f| !known.contains(f))
        .map(|f| literal(f))
        .collect();
    if patterns.is_empty() {
        return Err(
            "Diese Dateien gehören schon zum gesicherten Stand. Öffne sie und nimm die Zugangsdaten heraus."
                .into(),
        );
    }
    exclude(root, &patterns).map_err(|t| t.to_string())
}

/// Genau diese eine Datei als Muster, auch mit Sonderzeichen im Namen.
fn literal(file: &str) -> String {
    let mut pattern = String::from("/");
    for c in file.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ' ') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern
}

/// Sichert nichts, was Zugangsdaten enthält.
pub(super) fn guard_secrets(repo: &Repo, root: &Path) -> Result<(), Trouble> {
    let files: Vec<String> = repo
        .status()
        .map_err(failed)?
        .into_iter()
        .filter(|c| {
            std::fs::read_to_string(root.join(&c.path))
                .is_ok_and(|text| !scan_secrets(&c.path, &text).is_empty())
        })
        .map(|c| c.path)
        .collect();
    if files.is_empty() {
        Ok(())
    } else {
        Err(Trouble::Secrets(files))
    }
}

/// Sichert nichts, worin noch ein halb gelöster Konflikt steht (ADR-0102).
fn guard_markers(repo: &Repo) -> Result<(), Trouble> {
    let head = repo.log(1).map_err(failed)?.into_iter().next();
    let found = match head {
        Some(head) => repo.leftovers_since(&head.id).map_err(failed)?,
        None => Vec::new(),
    };
    match found.first() {
        None => Ok(()),
        Some(left) => Err(failed(format!(
            "In {} stehen ab Zeile {} noch Konfliktzeichen. Löse den Konflikt auf oder sichere die Datei selbst unter „Git“, wenn das so sein soll.",
            left.path, left.line
        ))),
    }
}

/// Werkzeuge, mit denen auf diesem Rechner gebaut werden kann.
pub fn available_tools(runner: &impl DirRunner, dir: &Path) -> Vec<String> {
    let python = if cfg!(windows) { "python" } else { "python3" };
    [
        ("Node.js with npm", "npm", vec!["--version"]),
        (
            "Python with pytest",
            python,
            vec!["-m", "pytest", "--version"],
        ),
        ("Rust with Cargo", "cargo", vec!["--version"]),
        ("Go", "go", vec!["version"]),
    ]
    .into_iter()
    .filter(|(_, program, args)| {
        runner
            .run_in(dir, program, args)
            .is_ok_and(|out| out.success)
    })
    .map(|(name, ..)| name.to_string())
    .collect()
}

/// Gibt eine zurückgestellte Aufgabe wieder frei.
pub fn unpark(root: &Path, id: &str) -> Result<(), String> {
    store::update(root, |r| {
        let task = r.task_mut(id)?;
        if task.status == TaskStatus::Blocked {
            task.status = TaskStatus::Open;
            task.blocked_reason = None;
        }
        Ok(())
    })
    .map_err(|e| e.to_string())
}

/// Lässt eine zurückgestellte Aufgabe weg, bei einem Teil auch die übrigen.
pub fn drop_task(root: &Path, id: &str, today: NaiveDate) -> Result<(), String> {
    let plan = store::load(root).map_err(|e| e.to_string())?;
    let changes: Vec<Change> = plan
        .map_or_else(|| vec![id.into()], |plan| dropped_with(&plan, id))
        .into_iter()
        .map(|id| Change::RemoveTask { id })
        .collect();
    roadmap::edit(root, &changes, today)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Bringt das Repository auf den Hauptstand. `true`, wenn dabei Änderungen des
/// Menschen gesichert wurden.
pub(super) fn settle_repo(repo: &Repo, root: &Path, base: &str) -> Result<bool, Trouble> {
    let head = repo.info().map_err(failed)?.head_branch.unwrap_or_default();
    let changed: Vec<String> = repo
        .status()
        .map_err(failed)?
        .into_iter()
        .map(|c| c.path)
        .collect();
    let own_branch = is_work_branch(&head);
    let mut saved = false;
    if !changed.is_empty() {
        if head == base {
            guard_secrets(repo, root)?;
            guard_markers(repo)?;
            let plan = format!("{}/", store::DIR);
            saved = changed.iter().any(|f| !f.starts_with(&plan));
            let message = if saved {
                "chore: Eigene Änderungen gesichert"
            } else {
                "chore: Plan aktualisiert"
            };
            commit_all(repo, message)?;
        } else if own_branch {
            // Angefangenes eines abgebrochenen Laufs. Der Branch bleibt lokal.
            commit_all(repo, PARKED)?;
        } else {
            return Err(failed(format!(
                "Auf dem Branch „{head}“ liegen ungesicherte Änderungen. Sichere sie zuerst unter „Git“."
            )));
        }
    }
    if head != base {
        // Wer das Aussehen während der Arbeit ändert, tut das auf dem
        // Arbeitsbranch. Scheitert der Versuch, soll die Wahl trotzdem gelten.
        let chosen = own_branch
            .then(|| design::load(root).ok().flatten())
            .flatten();
        repo.switch_branch(base).map_err(failed)?;
        if let Some(choice) = chosen
            && design::load(root).ok().flatten().as_ref() != Some(&choice)
        {
            design::save(root, &choice).map_err(failed)?;
        }
    }
    Ok(saved)
}

impl<'a, R: DirRunner + Clone> Workshop<'a, R> {
    pub fn new(
        root: &Path,
        runner: R,
        supplies: Supplies<'a>,
        emit: &'a mut dyn FnMut(CrewEvent),
    ) -> Self {
        Self {
            root: root.to_path_buf(),
            checker: ReadyChecker::new(root, runner.clone()).guarded(Some(PackageGate::new(
                root,
                supplies.packages.http,
                supplies.packages.cooldown,
            ))),
            runner,
            supplies,
            emit,
        }
    }

    pub(super) fn repo(&self) -> Result<Repo, Trouble> {
        Repo::open(&self.root)
            .map(|repo| repo.stoppable(self.supplies.cancel))
            .map_err(failed)
    }

    pub(super) fn stopped(&self) -> Result<(), Trouble> {
        if self.supplies.cancel.load(Ordering::Relaxed) {
            Err(Trouble::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Der Grund eines Fehlschlags. Anhalten geht immer vor, dann das Budget:
    /// Ist es mitten im Schritt aufgebraucht, war nicht der Schritt schuld.
    fn trouble(&self, summary: &str) -> Trouble {
        if let Err(cancelled) = self.stopped() {
            return cancelled;
        }
        match (self.supplies.budget)() {
            Err(message) => Trouble::Budget(message),
            Ok(()) => classify(summary),
        }
    }

    /// Der Agent für den laufenden Schritt: `by`, sonst der des Produkts.
    fn hire(&self, by: Option<HarnessKind>, autonomy: Autonomy) -> Result<Box<dyn Agent>, Trouble> {
        match by {
            Some(kind) => (self.supplies.helper)(kind, autonomy).map_err(Trouble::Agent),
            None => Ok((self.supplies.agent)(autonomy)),
        }
    }

    fn is_simple(&self, task: &TaskRef) -> Result<bool, Trouble> {
        let plan = store::load(&self.root).map_err(failed)?;
        Ok(plan.is_some_and(|plan| plan.tasks.iter().any(|t| t.id == task.id && simple(t))))
    }

    /// Fragt nur lesend und lässt eine unlesbare Antwort einmal wiederholen.
    pub(super) fn ask<T>(
        &mut self,
        journey: &Journey,
        prompt: String,
        read: impl Fn(&str) -> Result<T, String>,
        again: impl Fn(&str) -> String,
    ) -> Result<T, Trouble> {
        let mut agent = self.hire(journey.cover, Autonomy::ReadOnly)?;
        let mut prompt = prompt;
        for last in [false, true] {
            self.stopped()?;
            let step = AgentStep {
                phase: Phase::Plan,
                prompt,
                read_only: true,
            };
            let emit = &mut *self.emit;
            let reply = agent.run(&step, &mut |tool, detail| {
                emit(CrewEvent::Activity {
                    tool: tool.into(),
                    detail: detail.into(),
                })
            })?;
            if !reply.success {
                return Err(self.trouble(if reply.summary.trim().is_empty() {
                    "Der Agent hat abgebrochen."
                } else {
                    &reply.summary
                }));
            }
            match read(&reply.summary) {
                Ok(value) => return Ok(value),
                Err(reason) if last => return Err(self.trouble(&reason)),
                Err(reason) => prompt = again(&reason),
            }
        }
        unreachable!("die zweite Runde kehrt immer zurück")
    }

    /// Lässt den Agenten auf einem eigenen Branch nachbessern, bis Bauen und
    /// Tests gelingen. Gibt Branch und Zusammenfassung zurück.
    fn mend(
        &mut self,
        journey: &Journey,
        problems: &[FailedCheck],
        order: Option<&Order>,
    ) -> Result<(String, String), Trouble> {
        self.keep_data();
        self.checker.begin();
        let mut agent = self.hire(journey.cover, Autonomy::Careful)?;
        let mut workspace = GitWorkspace::open(&self.root)?.stoppable(self.supplies.cancel);
        let emit = &mut *self.emit;
        let repair = Repair {
            agent: agent.as_mut(),
            workspace: &mut workspace,
            checker: &self.checker,
            delivery: None,
            cancel: self.supplies.cancel,
            rounds: MAX_ATTEMPTS,
        };
        let target = FixTarget::NewBranch {
            branch: REPAIR_BRANCH.into(),
            base: journey.base.clone(),
        };
        let mut tell = |event| {
            if let RepairEvent::Activity { tool, detail } = event {
                emit(CrewEvent::Activity { tool, detail });
            }
        };
        let outcome = match order {
            Some(order) => repair.run_order(&target, problems, order, &mut tell),
            None => repair.run(&target, problems, &mut tell),
        };
        match (outcome.success, outcome.branch) {
            (true, Some(branch)) => Ok((branch, outcome.summary)),
            _ => Err(self.trouble(&outcome.summary)),
        }
    }

    /// Schließt Lücken in Paketen ohne Agenten (ADR-0114). `None`, wenn das nicht
    /// geht oder danach etwas nicht mehr läuft; der Stand ist dann wie vorher.
    fn close_holes(&mut self, journey: &Journey) -> Result<Option<Built>, Trouble> {
        // Ohne Prüfungen sieht niemand, ob ein großer Sprung etwas zerstört.
        if self.checker.checks().is_empty() {
            return Ok(None);
        }
        self.keep_data();
        self.checker.begin();
        let repo = self.repo()?;
        let mut workspace = GitWorkspace::open(&self.root)?.stoppable(self.supplies.cancel);
        let (branch, _) = crate::flow::Workspace::start_branch(&mut workspace, REPAIR_BRANCH)?;
        let result = self.raise_and_check(&repo);
        if matches!(result, Ok(true)) {
            return Ok(Some(Built {
                commit: self.adopt(&journey.base, &branch, REPAIR_BRANCH)?,
                summary: "Sicherheitslücken in Bausteinen geschlossen".into(),
                light: None,
            }));
        }
        // Der Ordner war sauber: Was jetzt neu ist, stammt aus diesem Versuch.
        for change in repo.status().map_err(failed)? {
            if change.unstaged == Some(crate::git::ChangeKind::Untracked) {
                let _ = std::fs::remove_file(self.root.join(&change.path));
            }
        }
        repo.abandon_branch(&branch, &journey.base)
            .map_err(failed)?;
        self.stopped()?;
        match result {
            // Dann ist der Agent an der Reihe.
            Err(Trouble::Failed(reason)) => {
                diagnostics::private_fault("Lücken nicht selbst geschlossen", reason);
                Ok(None)
            }
            other => other.map(|_| None),
        }
    }

    /// Sind danach weniger Lücken offen, und läuft noch alles? Den Blick in den
    /// Browser holt die nächste Endkontrolle nach.
    fn raise_and_check(&mut self, repo: &Repo) -> Result<bool, Trouble> {
        let open = |shop: &Self| {
            (shop.supplies.vulnerabilities)(&scan_packages(&shop.root).packages)
                .map(|holes| holes.iter().filter(|v| v.fixed.is_some()).count())
                .map_err(failed)
        };
        let before = open(self)?;
        let PackageRules { http, cooldown } = self.supplies.packages;
        let inspector =
            Inspector::new(http, cooldown, chrono::Utc::now()).with_registries_of(&self.root);
        close_holes(&self.root, &self.runner, &inspector).map_err(failed)?;
        self.stopped()?;
        if repo.status().map_err(failed)?.is_empty() {
            return Ok(false);
        }
        if let Some(gate) = self.checker.gate()?.filter(CheckResult::failed) {
            return Err(failed(gate.output));
        }
        for check in self.checker.checks() {
            self.stopped()?;
            let result = self.checker.run(&check);
            if result.failed() {
                return Err(failed(format!("{}: {}", result.name, result.output)));
            }
        }
        // Erst jetzt: Die Schranke kann Versionen noch getauscht haben.
        if open(self)? >= before {
            return Ok(false);
        }
        guard_secrets(repo, &self.root)?;
        commit_all(repo, "fix(deps): Sicherheitslücken in Bausteinen schließen")?;
        Ok(true)
    }

    /// Der geprüfte Zwischenstand dieser Aufgabe, falls sie unterbrochen wurde.
    /// Das Projekt steht danach auf ihrem Branch. Mit der Unterhaltung eines
    /// anderen Agenten kann `worker` nichts anfangen, mit dem Stand schon.
    fn unfinished(
        &self,
        journey: &Journey,
        task: &TaskRef,
        worker: HarnessKind,
    ) -> Result<Option<Progress>, Trouble> {
        let base = &journey.base;
        let file = DraftFile(&self.supplies.draft);
        let Some(mut draft) = file.load().filter(|d| d.task == task.id) else {
            return Ok(None);
        };
        if draft.by.unwrap_or(journey.harness) != worker {
            draft.progress.memory = Memory::default();
        }
        let repo = self.repo()?;
        match reopen(&repo, &self.root, base, &draft.progress) {
            Ok(true) => return Ok(Some(draft.progress)),
            Ok(false) => {}
            Err(err) => {
                diagnostics::private_fault("Angefangene Aufgabe nicht fortgesetzt", err);
                settle_repo(&repo, &self.root, base)?;
            }
        }
        file.clear();
        Ok(None)
    }

    /// Lässt eine Aufgabe im geführten Ablauf bauen, erst mit einem scheiternden
    /// Test, und nimmt sie in den Hauptstand auf. Gibt Commit und Zusammenfassung
    /// zurück.
    fn guided(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        agent: &mut dyn Agent,
        tracker: &mut dyn TaskTracker,
        goal: &str,
        by: Option<HarnessKind>,
    ) -> Result<(String, String), Trouble> {
        let worker = by.unwrap_or(journey.harness);
        let wanted = tracker.branch().to_string();
        let from = self.unfinished(journey, task, worker)?;
        (self.emit)(CrewEvent::Task {
            task: task.clone(),
            resumed: from.is_some(),
            by,
        });
        self.keep_data();
        self.checker.begin();
        let mut workspace = GitWorkspace::open(&self.root)?.stoppable(self.supplies.cancel);
        let mut notebook = Notebook {
            file: DraftFile(&self.supplies.draft),
            task: task.id.clone(),
            by: worker,
        };
        let emit = &mut *self.emit;
        let outcome = Flow {
            agent,
            workspace: &mut workspace,
            checker: &self.checker,
            delivery: None,
            task: Some(tracker),
            issue: None,
            cancel: self.supplies.cancel,
            limits: FlowLimits {
                needs_tests: true,
                ..FlowLimits::default()
            },
            prover: None,
            journal: Some(&mut notebook),
            from,
        }
        .run(goal, &mut |event| emit(CrewEvent::Flow { event }));
        let built = match (outcome.success, outcome.branch) {
            (true, Some(branch)) => self
                .adopt(&journey.base, &branch, &wanted)
                .map(|commit| (commit, outcome.summary)),
            _ => Err(self.trouble(&outcome.summary)),
        };
        // Übernommen oder gescheitert: Der nächste Anlauf beginnt neu. Alles
        // andere war nur eine Unterbrechung, auch wenn danach jemand anders
        // weitermacht.
        if matches!(built, Ok(_) | Err(Trouble::Failed(_))) {
            DraftFile(&self.supplies.draft).clear();
        }
        built
    }

    /// Hebt die jetzigen Daten auf, bevor ein Agent arbeitet. Gelingt das nicht,
    /// geht die Arbeit trotzdem weiter; streng ist erst [`Self::rehearse`].
    pub(super) fn keep_data(&self) {
        if Block::of(&self.root).is_some()
            && let Err(err) = self.supplies.vault.keep(&self.root.join(DATA))
        {
            diagnostics::fault("Daten vor der Arbeit nicht kopiert", err);
        }
    }

    /// Legt das Startbild des Probelaufs zum jetzigen Stand.
    fn portray(&self, journey: &Journey, report: &Report) {
        let (Some(state), Some(name)) = (journey.savepoints.first(), report.pictures.first())
        else {
            return;
        };
        let known: Vec<&str> = journey
            .savepoints
            .iter()
            .map(|s| s.commit.as_str())
            .collect();
        if let Some(file) = picture_file(&self.root, name)
            && let Err(err) = self
                .supplies
                .vault
                .album()
                .take(&state.commit, &file, &known)
        {
            diagnostics::fault("Startbild des Stands nicht abgelegt", err);
        }
    }

    /// Sichert die Daten noch einmal und probiert neue Umstellungen an der Kopie.
    fn rehearse(&self) -> Result<(), Trouble> {
        let data = self.root.join(DATA);
        if Block::of(&self.root).is_none() || vault::now(&data).is_none() {
            return Ok(());
        }
        let vault = &self.supplies.vault;
        if let Some(copy) = vault.keep(&data).map_err(failed)? {
            let git_dir = repo_dir(&self.root)?;
            let tried = rehearse(&self.root, &git_dir, vault, &copy, &self.runner);
            self.stopped()?;
            tried.map_err(Trouble::Failed)?;
        }
        Ok(())
    }

    /// Ein Agent darf die Klickwege, an denen seine Arbeit gemessen wird, nicht
    /// ändern (ADR-0125). Das Projekt steht auf seinem Branch.
    fn shield_routes(&self, base: &str) -> Result<(), Trouble> {
        if bring_file(&self.root, base, KEPT)? {
            self.repo()?
                .commit("chore: Klickwege wiederhergestellt")
                .map_err(failed)?;
        }
        Ok(())
    }

    /// Nimmt einen geprüften Branch in den Hauptstand auf.
    pub(super) fn adopt(
        &self,
        base: &str,
        branch: &str,
        attempts_of: &str,
    ) -> Result<String, Trouble> {
        self.rehearse()?;
        let repo = self.repo()?;
        repo.switch_branch(branch).map_err(failed)?;
        self.shield_routes(base)?;
        repo.switch_branch(base).map_err(failed)?;
        git(&self.root, &["merge", "--ff-only", "--quiet", branch])?;
        let numbered = format!("{attempts_of}-");
        let stale: Vec<String> = repo
            .branches()
            .map_err(failed)?
            .into_iter()
            .map(|b| b.name)
            .filter(|n| {
                n == branch
                    || n == attempts_of
                    || n.strip_prefix(&numbered)
                        .is_some_and(|rest| rest.parse::<u32>().is_ok())
            })
            .collect();
        let refs: Vec<&str> = stale.iter().map(String::as_str).collect();
        // Aufräumen ist Kür, der Stand ist schon übernommen.
        let _ = repo.delete_branches(&refs, base, true);
        git(&self.root, &["rev-parse", "HEAD"])
    }

    /// Laufen die Bausteine mit Datenbank auf diesem Rechner?
    fn blocks_work(&self) -> bool {
        self.runner
            .run_in(&self.root, "node", &["--version"])
            .is_ok_and(|out| out.success && node_is_enough(&out.stdout))
    }

    /// Baut den Baustein ein, den das Produktbild verlangt. Danach ist er ein
    /// gesicherter Stand wie jeder andere.
    fn lay_foundation(&self, journey: &Journey) -> Result<(), Trouble> {
        let storage = journey.picture.as_ref().map(|p| p.storage);
        let Some(block) = storage.and_then(Storage::block) else {
            return Ok(());
        };
        if Block::of(&self.root).is_some() || !self.blocks_work() {
            return Ok(());
        }
        if add_block(&self.root, &journey.name, block).map_err(failed)? {
            commit_all(
                &self.repo()?,
                "feat: Grundlage mit eigener Datenbank eingebaut",
            )?;
        }
        Ok(())
    }

    pub(super) fn keys(&self) -> Vec<ProductKey> {
        self.supplies
            .keys
            .map(|keys| keys.list(&self.root))
            .unwrap_or_default()
    }

    /// Stimmt die Liste der Schlüssel, und steht keiner davon im Projekt?
    fn key_problems(&self, repo: &Repo) -> Result<Vec<Problem>, Trouble> {
        let mut problems = Vec::new();
        if let Some(flaw) = keys::flaw(&self.root) {
            problems.push(Problem::blocking("Liste der Zugangsschlüssel", flaw));
        }
        if let Some(keys) = self.supplies.keys {
            let files = repo.tracked_files().map_err(failed)?;
            let told = keys.told_in(&self.root, &files).map_err(failed)?;
            if !told.is_empty() {
                problems.push(Problem::blocking(
                    "Zugangsschlüssel im Projekt",
                    format!(
                        "An access key the user entered stands in these files:\n- {}\nRemove it \
                         there and make sure the product never writes it into a file.",
                        told.join("\n- ")
                    ),
                ));
            }
        }
        Ok(problems)
    }

    /// Kommen Fremde oder andere Konten an Daten? Probiert es am fertigen Stand
    /// aus (ADR-0064). Sagt auch, ob es sich ausprobieren ließ.
    fn open_data(&self) -> (bool, Vec<Problem>) {
        let report = inspect_access(&self.root, "HEAD", &self.runner, self.supplies.cancel);
        let list = |audience: Audience| {
            let found: Vec<String> = report
                .iter()
                .flat_map(|r| &r.exposures)
                .filter(|e| e.audience == audience)
                .map(|e| {
                    let what = match (e.seen, e.change) {
                        (true, true) => "read and change",
                        (false, true) => "change",
                        _ => "read",
                    };
                    format!("- {}: can {what} entries of others", e.name)
                })
                .collect();
            (!found.is_empty()).then(|| found.join("\n"))
        };
        let strangers = list(Audience::Everyone).map(|found| {
            Problem::blocking(
                "Fremde kommen ohne Anmeldung an Daten",
                format!(
                    "DEVwerft started the product with test accounts. Without signing in, a \
                     stranger got through:\n{found}\nProtect these addresses as AGENTS.md \
                     describes and add tests with a stranger."
                ),
            )
        });
        let members = list(Audience::Members).map(|found| Problem {
            blocking: false,
            ..Problem::blocking(
                "Angemeldete kommen an Einträge anderer",
                format!(
                    "DEVwerft started the product with test accounts. One that belongs to no \
                     group of the owner got through:\n{found}\nLimit every query to the signed-in user or, for shared \
                     entries, to the members of their group, and add tests with an account outside \
                     the group."
                ),
            )
        });
        let roles = [
            (
                Audience::Readers,
                "Wer nur lesen darf, kann trotzdem ändern",
                "A member with the role `reader` changed or added something",
                "Every INSERT, UPDATE and DELETE must check that the role may write, as `WRITABLE` in \
                 `server/entries.js` does. Answer 403.",
            ),
            (
                Audience::Writers,
                "Mitglieder ohne Verwaltung können Gruppen verwalten",
                "A member who does not manage the group changed members, roles or invitation links",
                "Only the role `owner` may do that. Answer 403.",
            ),
        ];
        let roles = roles.into_iter().filter_map(|(audience, title, what, rule)| {
            let found = list(audience)?;
            Some(Problem {
                blocking: false,
                ..Problem::blocking(
                    title,
                    format!(
                        "DEVwerft started the product with test accounts. {what}:\n{found}\n{rule} \
                         Add a test for each role."
                    ),
                )
            })
        });
        let problems = strangers.into_iter().chain(members).chain(roles).collect();
        (report.is_some(), problems)
    }

    /// Plant einen Bericht ein und sichert den Plan.
    fn enter(&self, report: &ResearchReport, wish: &str) -> Result<usize, Trouble> {
        let planned =
            plan_into_roadmap(&self.root, report, wish, (self.supplies.today)()).map_err(failed)?;
        commit_all(
            &self.repo()?,
            &format!("chore: Plan um {} Aufgaben ergänzt", planned.tasks.len()),
        )?;
        Ok(planned.tasks.len())
    }
}

/// Das gewählte Aussehen (ADR-0041) als Anhang für eigene Aufträge. Den
/// Ablauf selbst versorgt der Arbeitsbereich.
fn look(root: &Path) -> String {
    design::brief(root).map_or_else(String::new, |brief| format!("\n\n{brief}"))
}

/// Der Auftrag, Hürden bei der Bedienung zu beheben. Absichtlich eng: Eine
/// allgemeine Bitte um Barrierefreiheit macht erfahrungsgemäß Funktionen kaputt.
fn smooth_prompt(
    root: &Path,
    journey: &Journey,
    barriers: &[FailedCheck],
    hint: Option<&str>,
) -> String {
    let findings: String = barriers
        .iter()
        .map(|b| {
            format!(
                "\n<barrier name=\"{}\">\n{}\n</barrier>\n",
                b.name,
                fence(Source::Page, b.excerpt.as_deref().unwrap_or_default())
            )
        })
        .collect();
    let hint = hint.map_or_else(String::new, |hint| {
        format!(
            "\nA previous attempt was discarded because:\n{}\nChoose a \
             smaller change this time.\n",
            fence(Source::Page, hint)
        )
    });
    format!(
        "DEVwerft opened the finished product in a real browser and measured where people get \
         stuck: people with weak eyesight, without a mouse, with a screen reader or on a phone. \
         Fix exactly the findings below with the smallest possible change.\n\
         Rules:\n\
         - All features must keep working exactly as before. DEVwerft uses every one of them again \
         afterwards and discards your change if one breaks.\n\
         - Keep visible texts, element order and layout. Do not restyle, restructure or clean up \
         anything else and add no packages.\n\
         - Fix the shared cause (one color variable, one component) instead of each place.\n\
         - Prefer real buttons, links, labels and form fields over ARIA attributes and key \
         handlers.\n\
         - Never make a finding disappear by hiding or removing the element or with \
         `aria-hidden`. Names and descriptions say what the element is for, in {}.\n\
         - Text needs a contrast of 4.5:1, large text 3:1, in light and dark mode.\n\
         - Do not skip, weaken or delete tests. Do not commit or push.\n\
         Reply in {} with one short sentence without jargon on what is better now.\n\
         {NOTICE}\n{findings}{hint}{}",
        language_name(&journey.language),
        language_name(&journey.language),
        look(root)
    )
}

fn plan_goal(root: &Path, journey: &Journey, wish: Option<&str>, tools: &[String]) -> String {
    let quality = quality(root, journey.taken.is_some());
    let language = language_name(&journey.language);
    let head = match wish {
        None => format!(
            "Plan the complete first version of this product:\n<product>\n{}\n</product>",
            journey.goal()
        ),
        Some(wish) => format!(
            "The product already exists. Plan this change the user asks for:\n<wish>\n{wish}\n\
             </wish>\n\nFor context, the product:\n<product>\n{}\n</product>",
            journey.goal()
        ),
    };
    let first = if wish.is_none() && Block::of(root).is_some() {
        "- The project already runs and has tests. The first sub-task turns the example entries \
         into the first real feature of this product, with a new migration file.\n"
    } else if wish.is_none() {
        "- The first sub-task creates a runnable skeleton: project manifest, .gitignore, an \
         automated test command that really runs, a start command and a first visible result. If \
         AGENTS.md exists, it also fills in the commands and the structure there.\n"
    } else if journey.taken.is_some() {
        "- If the project has no automated test command that really runs, the first sub-task adds a \
         small one in package.json, together with the first piece of the change.\n"
    } else {
        ""
    };
    let tools = if tools.is_empty() {
        "none besides Git".into()
    } else {
        tools.join(", ")
    };
    format!(
        "{head}\n\n{quality}\n\nRules for the sub-tasks:\n{first}\
         - Work in thin vertical slices: after every sub-task the product runs and can do \
           something more.\n\
         - Every sub-task contains behaviour that automated tests can prove. Documentation is \
           never a sub-task of its own; it belongs to the sub-task it describes. The README \
           explains in plain words how to start and use the product.\n\
         - Between 1 and 12 sub-tasks, each completed by one agent in one go.\n\
         - A sub-task may have one more field than the schema shows. Add `\"routine\": true` only if a less experienced engineer could follow your \
           description without making a decision: a familiar pattern, few files, no tricky logic. \
           Never for the first sub-task of a new product, for anything about sign-in, permissions, \
           secrets, payments or moving stored data, or when in doubt.\n\
         - Installed tools on this computer: {tools}. Use nothing else.\n\
         - Decide every open question yourself; nobody will answer.\n\
         - Write titles as short results the user understands, in {language}, without jargon."
    )
}

impl<R: DirRunner + Clone> Crew for Workshop<'_, R> {
    fn allowance(&mut self) -> Result<(), Trouble> {
        (self.supplies.budget)().map_err(Trouble::Budget)
    }

    fn forecast(&mut self, journey: &Journey) -> Option<Estimate> {
        (self.supplies.forecast)(journey)
    }

    fn open_keys(&mut self, _: &Journey) -> Vec<String> {
        let open = self.keys().into_iter().filter(ProductKey::open);
        open.map(|key| key.service).collect()
    }

    fn spent(&mut self, journey: &Journey) -> Option<u64> {
        (self.supplies.spent)(journey)
    }

    fn settle(&mut self, journey: &Journey) -> Result<bool, Trouble> {
        settle_repo(&self.repo()?, &self.root, &journey.base)
    }

    fn survey(&mut self, _journey: &Journey) -> Option<Found> {
        takeover::taken(&self.root)
    }

    fn picture(&mut self, journey: &Journey) -> Result<ProductPicture, Trouble> {
        if let Some(found) = &journey.taken {
            let prompt =
                picture::taken_prompt(found, &journey.idea, &journey.wishes, &journey.language);
            let mut picture = self.ask(journey, prompt, parse_picture, picture::format_prompt)?;
            // Wo die Einträge liegen, steht schon fest.
            picture.storage = Storage::Browser;
            picture.questions.clear();
            return Ok(picture);
        }
        let tools = available_tools(&self.runner, &self.root);
        let mut prompt =
            picture::prompt(&journey.idea, &journey.language, &tools, self.blocks_work());
        if design::brief(&self.root).is_some() {
            prompt.push_str(
                "\n\nThe user has already chosen the look and can change it at any time. Ask \
                 nothing about colours, fonts or style.",
            );
        }
        prompt.push_str(&journey.standing());
        self.ask(journey, prompt, parse_picture, picture::format_prompt)
    }

    fn plan(&mut self, journey: &Journey, wish: Option<&str>) -> Result<usize, Trouble> {
        // Markierte Stellen sind schon genau beschrieben: eine Aufgabe, ohne
        // dass ein Agent erst planen muss (ADR-0071).
        if let Some((text, Some(brief))) = wish.map(split) {
            let title = text.lines().next().unwrap_or_default().to_string();
            let task = Subtask {
                title: title.trim_end_matches(':').to_string(),
                description: brief.to_string(),
                estimate_hours: 1.0,
                routine: true,
                ..Subtask::default()
            };
            let report = ResearchReport {
                title: task.title.clone(),
                subtasks: vec![task],
                ..ResearchReport::default()
            };
            return self.enter(&report, text);
        }
        let tools = available_tools(&self.runner, &self.root);
        if wish.is_none() {
            self.lay_foundation(journey)?;
        }
        let goal = plan_goal(&self.root, journey, wish, &tools) + &look(&self.root);
        let mut agent = self.hire(journey.cover, Autonomy::ReadOnly)?;
        let emit = &mut *self.emit;
        let outcome = Research {
            agent: agent.as_mut(),
            root: &self.root,
            knowledge: self.supplies.knowledge,
            skills: None,
            install_skills: false,
            issue: None,
            cancel: self.supplies.cancel,
        }
        .run(&goal, &mut |event| {
            if let ResearchEvent::Activity { tool, detail } = event {
                emit(CrewEvent::Activity { tool, detail });
            }
        })?;
        let mut report = outcome.report;
        // Der Plan geht in jeden späteren Auftrag, fremde Worte blieben dort ohne
        // Kennzeichnung.
        let short = wish.map_or(journey.idea.as_str(), |wish| split_reports(wish).0);
        if report.subtasks.is_empty() {
            report.subtasks.push(Subtask {
                title: if report.title.trim().is_empty() {
                    short.chars().take(80).collect()
                } else {
                    report.title.clone()
                },
                description: report.summary.clone(),
                estimate_hours: 4.0,
                ..Subtask::default()
            });
        }
        self.enter(&report, short)
    }

    fn next_task(&mut self) -> Result<Option<TaskRef>, Trouble> {
        let Some(plan) = store::load(&self.root).map_err(failed)? else {
            return Ok(None);
        };
        Ok(next_tasks(&plan, 1).into_iter().next().map(|t| TaskRef {
            id: t.id,
            title: t.title,
        }))
    }

    fn build(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        hint: Option<&str>,
        by: Option<HarnessKind>,
    ) -> Result<Built, Trouble> {
        let strong = self.hire(by, Autonomy::Careful)?;
        let worker = by.unwrap_or(journey.harness);
        // Hakte die Aufgabe schon, baut gleich das starke Modell.
        let sparing =
            journey.thrift == Thrift::Balanced && hint.is_none() && self.is_simple(task)?;
        let find = self.supplies.light;
        let find = move |model: Option<&str>| {
            sparing
                .then(|| find(worker, Autonomy::Careful, model))
                .flatten()
        };
        let mut agent = Tandem::new(strong, &find);
        let mut tracker = RoadmapTask::load(&self.root, &task.id, (self.supplies.today)())?;
        let quality = quality(&self.root, journey.taken.is_some());
        let mut goal = format!(
            "{}\nThis is one step of the following product. Build only this step.\n<product>\n{}\
             \n</product>\n\n{quality}\n- All texts inside the product are in {}.",
            tracker.brief(),
            journey.goal(),
            language_name(&journey.language)
        );
        if let Some(hint) = hint {
            goal.push_str(&format!("\n\n<hint>\n{hint}\n</hint>"));
        }
        let (commit, summary) = self.guided(journey, task, &mut agent, &mut tracker, &goal, by)?;
        Ok(Built {
            commit,
            summary,
            light: agent.result(),
        })
    }

    fn mend_fault(&mut self, journey: &Journey, mending: &Mending) -> Result<Built, Trouble> {
        let mut agent = self.hire(journey.cover, Autonomy::Careful)?;
        let mut tracker = FaultTask {
            task: mending.task(),
            branch: REPAIR_BRANCH,
        };
        let goal = format!(
            "{}\n\nThis is the product:\n<product>\n{}\n</product>\n\n{}\n\
             - All texts inside the product are in {}.",
            mending::order(mending),
            journey.goal(),
            quality(&self.root, journey.taken.is_some()),
            language_name(&journey.language)
        );
        let (commit, summary) = self.guided(
            journey,
            &mending.task(),
            agent.as_mut(),
            &mut tracker,
            &goal,
            journey.cover,
        )?;
        Ok(Built {
            commit,
            summary,
            light: None,
        })
    }

    fn diagnose(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<String, Trouble> {
        self.find_cause(journey, task, tried)
    }

    fn split(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<Vec<String>, Trouble> {
        self.take_apart(journey, task, tried)
    }

    fn advise(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<Vec<Way>, Trouble> {
        self.find_ways(journey, task, tried)
    }

    fn park(&mut self, task: &TaskRef, reason: &str) -> Result<(), Trouble> {
        let today = (self.supplies.today)();
        store::update(&self.root, |r| task_blocked(r, &task.id, reason, today)).map_err(failed)?;
        commit_all(
            &self.repo()?,
            &format!("chore: Aufgabe {} zurückgestellt", task.id),
        )?;
        Ok(())
    }

    fn parked(&mut self) -> Result<Vec<StuckTask>, Trouble> {
        Ok(store::load(&self.root)
            .map_err(failed)?
            .map(|plan| {
                plan.tasks
                    .iter()
                    .filter(|t| t.status == TaskStatus::Blocked)
                    .map(|t| StuckTask {
                        id: t.id.clone(),
                        title: t.title.clone(),
                        reason: t.blocked_reason.clone().unwrap_or_default(),
                        ways: Vec::new(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn inspect(&mut self, journey: &Journey) -> Result<Inspection, Trouble> {
        let mut problems = Vec::new();
        let gate = self.checker.gate()?.filter(CheckResult::failed);
        let checks = if gate.is_none() {
            self.checker.checks()
        } else {
            Vec::new()
        };
        let mut facts = Facts {
            checks: checks.len(),
            ..Facts::default()
        };
        problems.extend(gate.map(|g| Problem::blocking(g.name, g.output)));
        for check in checks {
            self.stopped()?;
            let result = self.checker.run(&check);
            if result.failed() {
                problems.push(Problem::blocking(result.name, result.output));
            }
        }
        self.stopped()?;
        let repo = self.repo()?;
        // Prüfungen dürfen Sperrdateien oder Erzeugtes hinterlassen. Das ist
        // keine Änderung des Menschen und soll auch nicht so heißen.
        guard_secrets(&repo, &self.root)?;
        commit_all(&repo, "chore: Stand nach der Endkontrolle")?;

        problems.extend(self.key_problems(&repo)?);
        let (access, exposed) = self.open_data();
        facts.access = access;
        problems.extend(exposed);
        self.stopped()?;

        let secrets = find_secrets(&repo).map_err(failed)?;
        if !secrets.is_empty() {
            let list: Vec<String> = secrets
                .iter()
                .map(|s| format!("{}:{} ({})", s.file, s.line, s.rule))
                .collect();
            problems.push(Problem::blocking(
                "Zugangsdaten im Code",
                format!(
                    "Remove these from the code and read them from configuration instead:\n{}",
                    list.join("\n")
                ),
            ));
        }
        let scan = scan_packages(&self.root);
        let mut unchecked: BTreeSet<String> = scan.unchecked.into_iter().map(|u| u.file).collect();
        if !scan.packages.is_empty() {
            let holes = match (self.supplies.vulnerabilities)(&scan.packages) {
                Ok(holes) => {
                    facts.blocks = scan.packages.len();
                    holes
                }
                Err(_) => {
                    // Ohne Netz holt die nächste Pflege das nach. Bis dahin gilt
                    // keine der Dateien als geprüft.
                    facts.offline = true;
                    unchecked.extend(scan.packages.iter().map(|p| p.file.clone()));
                    Vec::new()
                }
            };
            facts.gaps = report::gaps(&holes);
            for v in holes {
                // Ohne verfügbare Korrektur gibt es nichts zu tun. Offen bleibt
                // es trotzdem und steht deshalb im Pflegebericht.
                let Some(fixed) = v.fixed else { continue };
                problems.push(Problem {
                    check: FailedCheck {
                        name: report::gap_name(&v.package),
                        // Die Kurzbeschreibung der Datenbank ist fremder
                        // Text und bleibt draußen, die Kennung genügt.
                        excerpt: Some(format!(
                            "{} {} in {} has a known vulnerability: {}. Raise it to at least \
                             {fixed} in the manifest (use overrides if it is a transitive \
                             dependency). Packages that need each other in the same version go up \
                             together. Never switch on legacy-peer-deps or force. Devwerft installs \
                             it afterwards.",
                            v.package, v.version, v.file, v.id
                        )),
                        own: true,
                        ..Default::default()
                    },
                    blocking: false,
                });
            }
        }
        // Erst wenn Bauen und Tests gelingen, lohnt der Blick in den Browser.
        let (mut trial, mut barriers) = (None, Vec::new());
        let commit = git(&self.root, &["rev-parse", "HEAD"])?;
        let (mut rerouted, mut recorded) = (Vec::new(), None);
        if !problems.iter().any(|p| p.blocking) {
            // Verglichen wird mit dem Stand des letzten Berichts, nicht mit dem
            // Beginn dieser Pflege: So zählt auch, was ein Agent erneuert hat, und
            // nach einem Neustart fehlt nichts.
            if let Some(last) = journey.care.as_ref().filter(|c| c.commit != commit)
                && let Some(before) = packages_at(&self.root, &last.commit)
            {
                facts.renewed = report::renewed(&before, &scan.packages);
            }
            if let Some(shows) = self.demonstrate(journey, &commit)? {
                // Gezeigt wurde gerade der jetzige Stand, auch wenn die Endkontrolle
                // danach noch etwas findet.
                self.portray(journey, &shows.report);
                trial = Some(shows.report);
                problems.extend(shows.problems);
                barriers = shows.barriers;
                rerouted = shows.rerouted;
                recorded = shows.recorded;
                // Mit den Klickwegen bekommt der Stand einen neuen Commit, sein
                // Bild geht mit.
                if let (Some(state), Some(made)) = (journey.savepoints.first(), &recorded) {
                    self.supplies.vault.album().again(&state.commit, made);
                }
            }
        }
        Ok(Inspection {
            problems,
            barriers,
            unchecked: unchecked.into_iter().collect(),
            trial,
            facts: Facts { commit, ..facts },
            rerouted,
            recorded,
        })
    }

    fn repair(&mut self, journey: &Journey, problems: &[FailedCheck]) -> Result<Built, Trouble> {
        // Nur beim ersten Mal: Danach steht der Grund des Scheiterns dabei.
        if problems.iter().all(|p| p.name.starts_with(HOLE))
            && let Some(built) = self.close_holes(journey)?
        {
            return Ok(built);
        }
        let mut problems = problems.to_vec();
        if journey.taken.is_some() {
            problems.push(FailedCheck {
                name: "Übernommenes Produkt".into(),
                excerpt: Some(quality(&self.root, true)),
                own: true,
                ..FailedCheck::default()
            });
        }
        let (branch, summary) = self.mend(journey, &problems, None)?;
        Ok(Built {
            commit: self.adopt(&journey.base, &branch, REPAIR_BRANCH)?,
            summary,
            light: None,
        })
    }

    fn smooth(
        &mut self,
        journey: &Journey,
        barriers: &[FailedCheck],
        hint: Option<&str>,
    ) -> Result<Built, Trouble> {
        let order = Order {
            prompt: smooth_prompt(&self.root, journey, barriers, hint),
            title: "fix: Bedienbarkeit verbessern".into(),
        };
        let (branch, summary) = self.mend(journey, barriers, Some(&order))?;
        self.still_works(journey)?;
        Ok(Built {
            commit: self.adopt(&journey.base, &branch, REPAIR_BRANCH)?,
            summary,
            light: None,
        })
    }

    fn polish(&mut self, journey: &Journey) -> Result<usize, Trouble> {
        let quality = quality(&self.root, journey.taken.is_some());
        let prompt = format!(
            "All planned work on this product is done:\n<product>\n{}\n</product>\n\n{quality}\n\n\
             You are the final reviewer before it reaches a user who cannot program. Read the \
             code and compare it with the product description and the rules. Do not edit files. \
             Report only serious gaps: missing features from the description, security holes, \
             crashes or data loss, promises that break in everyday use over several days or after a \
             restart, clearly slow parts, unusable without mouse or on a phone, or a \
             README that does not explain how to start it. No matters of taste.\n\
             Reply with a single JSON object in a ```json block, texts in {}:\n\
             {{\"title\": \"short title\", \"summary\": \"one sentence verdict\", \"subtasks\": \
             [{{\"title\": \"...\", \"description\": \"what is wrong, where, and how to fix it\", \
             \"acceptance\": [\"provable by an automated test\"], \"estimate_hours\": 2}}]}}\n\
             At most {MAX_POLISH_TASKS} sub-tasks, most important first. An empty list means the \
             product is ready.{}",
            journey.goal(),
            language_name(&journey.language),
            look(&self.root) + &keys::standing(&self.keys())
        );
        let mut report = self.ask(journey, prompt, parse_report, |reason| {
            format!(
                "Devwerft could not read your answer ({reason}). Reply again with ONLY the JSON \
                 object in a ```json block: title, summary, subtasks."
            )
        })?;
        report.subtasks.truncate(MAX_POLISH_TASKS);
        if report.subtasks.is_empty() {
            return Ok(0);
        }
        self.enter(&report, "Feinschliff")
    }

    fn majors(&mut self, _: &Journey) -> Vec<Jump> {
        match self.supplies.annex {
            Some(_) => self.find_majors(),
            None => Vec::new(),
        }
    }

    fn overhaul(&mut self, journey: &Journey, jump: &Jump) -> Result<Built, Trouble> {
        self.switch_over(journey, jump)
    }

    fn overhaul_reached(&mut self, jump: &Jump) -> usize {
        self.annex_reached(jump)
    }

    fn update(&mut self, journey: &Journey) -> Result<Option<Built>, Trouble> {
        if journey.overhaul.wanted.is_none() {
            self.drop_annex()?;
        }
        self.keep_data();
        let projects = detect_projects(&self.root);
        if projects.is_empty() {
            return Ok(None);
        }
        let PackageRules { http, cooldown } = self.supplies.packages;
        let inspector =
            Inspector::new(http, cooldown, chrono::Utc::now()).with_registries_of(&self.root);
        let repo = self.repo()?;
        let mut workspace = GitWorkspace::open(&self.root)?.stoppable(self.supplies.cancel);
        let (branch, _) = crate::flow::Workspace::start_branch(&mut workspace, CARE_BRANCH)?;
        let result = match commit_updates(&repo, &projects, &[], &self.runner, &inspector) {
            Err(DepsError::NothingToUpdate | DepsError::Waiting(_)) => Ok(None),
            Err(err) => Err(self.trouble(&err.to_string())),
            Ok(_) => {
                let broken: Vec<String> = self
                    .checker
                    .checks()
                    .iter()
                    .map(|c| self.checker.run(c))
                    .filter(|r| r.failed())
                    .map(|r| r.name)
                    .collect();
                self.stopped().and(if broken.is_empty() {
                    Ok(Some(()))
                } else {
                    Err(failed(broken.join(", ")))
                })
            }
        };
        match result {
            Ok(Some(())) => {
                // Was die Prüfungen erzeugt haben, gehört nicht zum Update.
                commit_all(&repo, "chore: Stand nach der Aktualisierung")?;
                Ok(Some(Built {
                    commit: self.adopt(&journey.base, &branch, CARE_BRANCH)?,
                    summary: "Bausteine aktualisiert".into(),
                    light: None,
                }))
            }
            other => {
                repo.abandon_branch(&branch, &journey.base)
                    .map_err(failed)?;
                other.map(|_| None)
            }
        }
    }
}
