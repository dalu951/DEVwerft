//! Unterbrochene Abläufe setzen am letzten geprüften Stand fort (ADR-0079).
//! Git und Stände sind echt, Agent, Prüfungen und Übergabe sind Attrappen.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use chrono::NaiveDate;
use devwerft_core::checkpoint::Checkpoints;
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, Delivery,
    DeliveryReport, Flow, FlowError, FlowEvent, FlowLimits, FlowOutcome, FlowRequest, GitWorkspace,
    Journal, Memory, Phase, Progress, RoadmapTask, TaskTracker,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{FlowRecord, FlowStore, SessionStatus};
use devwerft_core::journey::prepare;
use devwerft_core::roadmap::{Phase as Stage, Roadmap, Task, TaskStatus, store};

type Work = fn(&Path) -> Result<&'static str, FlowError>;

const PLAN: Work = |_| Ok("1. Suche bauen");
const TESTS: Work = |root| {
    write(root, "tests/suche.rs", "#[test]\nfn sucht() {}\n");
    Ok("Tests geschrieben")
};
const IMPLEMENT: Work = |root| {
    write(root, "src/suche.rs", "pub fn suche() {}\n");
    Ok("Suche umgesetzt")
};
const REVIEW: Work = |_| Ok("Keine Befunde");
const LIMIT: Work = |_| {
    Err(FlowError::Limit {
        message: "You've hit your limit · resets 11pm".into(),
        until: Some(1_800_000_000),
    })
};
/// Schreibt die Hälfte und stößt dann an die Grenze.
const HALF: Work = |root| {
    write(root, "src/halb.rs", "// angefangen\n");
    LIMIT(root)
};

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

#[derive(Default)]
struct Scripted {
    root: PathBuf,
    works: Vec<Work>,
    asked: Vec<(Phase, String)>,
    memory: Memory,
    /// Die alte Unterhaltung gibt es nicht mehr.
    amnesia: bool,
}

impl Agent for Scripted {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.asked.push((step.phase, step.prompt.clone()));
        if self.amnesia && self.memory.conversation.is_some() {
            self.amnesia = false;
            return Err(FlowError::Agent("No conversation found".into()));
        }
        self.memory.conversation = Some("gespraech".into());
        activity("Edit", "src");
        assert!(!self.works.is_empty(), "unerwartet: {}", step.prompt);
        self.works.remove(0)(&self.root).map(|summary| AgentReply {
            success: true,
            summary: summary.into(),
        })
    }
    fn memory(&self) -> Memory {
        self.memory.clone()
    }
    fn recall(&mut self, memory: &Memory) {
        self.memory = memory.clone();
    }
    fn forget(&mut self) {
        self.memory.conversation = None;
    }
}

/// Tests sind grün, sobald die Suche da ist.
struct Files {
    root: PathBuf,
    runs: Cell<u32>,
}

impl Checker for Files {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests".into(),
            kind: CheckKind::Test,
            dir: self.root.clone(),
            program: "x".into(),
            args: vec![],
        }]
    }
    fn run(&self, check: &Check) -> CheckResult {
        self.runs.set(self.runs.get() + 1);
        CheckResult {
            name: check.name.clone(),
            outcome: if self.root.join("src/suche.rs").is_file() {
                CheckOutcome::Passed
            } else {
                CheckOutcome::Failed
            },
            output: String::new(),
            count: None,
        }
    }
}

struct Server {
    down: bool,
    published: u32,
}

impl Delivery for Server {
    fn publish(
        &mut self,
        _: &str,
        base: Option<&str>,
        _: &str,
        body: &str,
    ) -> Result<DeliveryReport, FlowError> {
        if self.down {
            return Err(FlowError::Delivery("Server nicht erreichbar".into()));
        }
        assert_eq!(base, Some("main"));
        assert!(body.contains("1. Suche bauen"), "{body}");
        assert!(body.contains("Suche umgesetzt"), "{body}");
        self.published += 1;
        Ok(DeliveryReport {
            pr_url: Some("https://example.org/pr/1".into()),
            note: "geöffnet".into(),
        })
    }
}

#[derive(Default)]
struct Notes(Vec<Progress>);

impl Journal for Notes {
    fn keep(&mut self, progress: &Progress) {
        self.0.push(progress.clone());
    }
}

struct Project {
    dir: tempfile::TempDir,
    amnesia: bool,
    server_down: bool,
}

struct Run {
    outcome: FlowOutcome,
    events: Vec<FlowEvent>,
    asked: Vec<(Phase, String)>,
    kept: Vec<Progress>,
    checks: u32,
    published: u32,
}

impl Run {
    fn phases(&self) -> Vec<Phase> {
        self.asked.iter().map(|(phase, _)| *phase).collect()
    }
    fn last(&self) -> Option<Progress> {
        self.kept.last().cloned()
    }
    /// Der Zwischenstand, wie er nach diesem Schritt auf der Platte lag.
    fn after(&self, phase: Phase) -> Option<Progress> {
        self.kept.iter().find(|p| p.done == phase).cloned()
    }
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projekt");
        fs::create_dir(&root).unwrap();
        let repo = Repo::init(&root).unwrap();
        repo.set_identity("Test", "test@example.org").unwrap();
        write(&root, "README.md", "hallo\n");
        repo.stage(&["README.md"]).unwrap();
        repo.commit("init").unwrap();
        if repo.info().unwrap().head_branch.as_deref() != Some("main") {
            repo.create_branch("main", true).unwrap();
        }
        Self {
            dir,
            amnesia: false,
            server_down: false,
        }
    }
    fn root(&self) -> PathBuf {
        self.dir.path().join("projekt")
    }
    fn repo(&self) -> Repo {
        Repo::open(&self.root()).unwrap()
    }
    fn commits(&self) -> Vec<String> {
        let log = self.repo().log(10).unwrap();
        log.into_iter().map(|c| c.summary).collect()
    }
    fn run(&self, works: &[Work], from: Option<Progress>) -> Run {
        self.run_task(works, from, None)
    }
    fn run_task(
        &self,
        works: &[Work],
        from: Option<Progress>,
        task: Option<&mut RoadmapTask>,
    ) -> Run {
        let root = self.root();
        let mut agent = Scripted {
            root: root.clone(),
            works: works.to_vec(),
            amnesia: self.amnesia,
            ..Scripted::default()
        };
        let mut workspace = GitWorkspace::open(&root)
            .unwrap()
            .with_stands(Checkpoints::new(&self.dir.path().join("staende")), "ablauf");
        let checker = Files {
            root,
            runs: Cell::new(0),
        };
        let mut server = Server {
            down: self.server_down,
            published: 0,
        };
        let mut notes = Notes::default();
        let mut events = Vec::new();
        let outcome = Flow {
            agent: &mut agent,
            workspace: &mut workspace,
            checker: &checker,
            delivery: Some(&mut server),
            task: task.map(|t| t as &mut dyn TaskTracker),
            issue: None,
            cancel: &AtomicBool::new(false),
            limits: FlowLimits::default(),
            prover: None,
            journal: Some(&mut notes),
            from,
        }
        .run("Füge eine Suche hinzu", &mut |e| events.push(e));
        assert!(agent.works.is_empty() || !outcome.success);
        Run {
            outcome,
            events,
            asked: agent.asked,
            kept: notes.0,
            checks: checker.runs.get(),
            published: server.published,
        }
    }
}

#[test]
fn nach_einer_nutzungsgrenze_wiederholt_sich_kein_fertiger_schritt() {
    let works = [PLAN, TESTS, IMPLEMENT, REVIEW];
    let phases = [Phase::Plan, Phase::Tests, Phase::Implement, Phase::Review];
    for at in 0..works.len() {
        let project = Project::new();
        let mut first = works[..at].to_vec();
        // Beim Planen darf der Agent noch nichts schreiben.
        first.push(if at == 0 { LIMIT } else { HALF });
        let stopped = project.run(&first, None);
        assert!(!stopped.outcome.success);
        assert_eq!(
            stopped.events[stopped.events.len() - 2],
            FlowEvent::Limit {
                until: Some(1_800_000_000)
            }
        );

        let resumed = project.run(&works[at..], stopped.last());
        assert!(
            resumed.outcome.success,
            "Schritt {at}: {}",
            resumed.outcome.summary
        );
        assert_eq!(resumed.phases(), phases[at..]);
        assert!(
            resumed
                .events
                .contains(&FlowEvent::Resumed { phase: phases[at] })
        );
        // Angefangenes blieb liegen und ging nicht verloren.
        assert_eq!(project.root().join("src/halb.rs").is_file(), at > 0);
        assert_eq!(resumed.outcome.summary, "Suche umgesetzt");
        assert_eq!(resumed.published, 1);
        assert_eq!(
            resumed.outcome.branch.as_deref(),
            Some("devwerft/fuege-eine-suche-hinzu")
        );
    }
}

/// Beginnt nach einer Grenze „Mein Produkt“, räumt es den Branch auf und sichert
/// die offene Arbeit dort als Zwischenstand.
#[test]
fn ein_zwischenstand_von_mein_produkt_wird_wieder_offene_arbeit() {
    let project = Project::new();
    let stopped = project.run(&[PLAN, TESTS, HALF], None);
    let branch = stopped.last().unwrap().branch;
    assert_eq!(prepare(&project.root()).unwrap(), "main");
    assert!(project.repo().status().unwrap().is_empty());

    let resumed = project.run(&[IMPLEMENT, REVIEW], stopped.last());
    assert!(resumed.outcome.success, "{}", resumed.outcome.summary);
    assert_eq!(resumed.outcome.branch.as_deref(), Some(branch.as_str()));
    let commits = project.commits();
    assert_eq!(commits.len(), 2, "{commits:?}");
    assert!(commits[0].starts_with("feat: "), "{commits:?}");
    assert!(project.root().join("src/halb.rs").is_file());
}

#[test]
fn der_agent_erfaehrt_was_fertig_ist() {
    let project = Project::new();
    let stopped = project.run(&[PLAN, TESTS, LIMIT], None);
    let resumed = project.run(&[IMPLEMENT, REVIEW], stopped.last());
    let first = &resumed.asked[0].1;
    assert!(first.contains("was interrupted"), "{first}");
    assert!(first.contains("planning, writing the failing tests."));
    assert!(first.contains("1. Suche bauen"));
    assert!(!resumed.asked[1].1.contains("was interrupted"));
}

#[test]
fn verworfene_dateien_kommen_aus_dem_letzten_stand_zurueck() {
    let project = Project::new();
    let stopped = project.run(&[PLAN, TESTS, LIMIT], None);
    let repo = project.repo();
    fs::remove_dir_all(project.root().join("tests")).unwrap();
    repo.switch_branch("main").unwrap();

    let resumed = project.run(&[IMPLEMENT, REVIEW], stopped.last());
    assert!(resumed.outcome.success, "{}", resumed.outcome.summary);
    assert_eq!(resumed.phases(), [Phase::Implement, Phase::Review]);
    assert!(project.root().join("tests/suche.rs").is_file());
}

#[test]
fn fremde_aenderungen_und_ein_geloeschter_branch_halten_an() {
    let project = Project::new();
    let stopped = project.run(&[PLAN, TESTS, LIMIT], None);
    fs::remove_dir_all(project.root().join("tests")).unwrap();
    project.repo().switch_branch("main").unwrap();
    write(&project.root(), "eigenes.txt", "x");
    let resumed = project.run(&[], stopped.last());
    assert!(
        resumed.outcome.summary.contains("nicht zu diesem Ablauf"),
        "{}",
        resumed.outcome.summary
    );
    assert_eq!(
        project.repo().info().unwrap().head_branch.as_deref(),
        Some("main")
    );

    fs::remove_file(project.root().join("eigenes.txt")).unwrap();
    let gone = Progress {
        branch: "weg".into(),
        ..stopped.last().unwrap()
    };
    let resumed = project.run(&[], Some(gone));
    assert!(!resumed.outcome.success);
    // Es bleibt fortsetzbar.
    assert_eq!(resumed.last().unwrap().done, Phase::Tests);
}

#[test]
fn eine_vergessene_unterhaltung_beginnt_neu() {
    let mut project = Project::new();
    let stopped = project.run(&[PLAN, TESTS, LIMIT], None);
    project.amnesia = true;
    let resumed = project.run(&[IMPLEMENT, REVIEW], stopped.last());
    assert!(resumed.outcome.success, "{}", resumed.outcome.summary);
    assert_eq!(resumed.asked[0], resumed.asked[1]);
    assert!(resumed.asked[1].1.contains("1. Suche bauen"));
}

#[test]
fn geprueftes_geht_ohne_agent_raus_geaendertes_wird_neu_geprueft() {
    for touched in [false, true] {
        let project = Project::new();
        let done = project.run(&[PLAN, TESTS, IMPLEMENT, REVIEW], None);
        // Wie nach einem Absturz kurz vor dem Commit.
        let verified = done.after(Phase::Verify).unwrap();
        assert_eq!(verified.commit, None);
        let status = std::process::Command::new("git")
            .args(["reset", "-q", "--mixed", "HEAD~1"])
            .current_dir(project.root())
            .status();
        assert!(status.unwrap().success());
        if touched {
            write(&project.root(), "src/mehr.rs", "// von Hand\n");
        }

        let resumed = project.run(&[], Some(verified));
        assert!(resumed.outcome.success, "{}", resumed.outcome.summary);
        assert_eq!(resumed.checks, u32::from(touched));
        assert_eq!(project.commits(), ["feat: Füge eine Suche hinzu", "init"]);
    }
}

#[test]
fn ein_gemachter_commit_entsteht_nicht_doppelt() {
    let project = Project::new();
    let done = project.run(&[PLAN, TESTS, IMPLEMENT, REVIEW], None);
    // Die App endete zwischen Commit und Merken.
    let resumed = project.run(&[], done.after(Phase::Verify));
    assert!(resumed.outcome.success, "{}", resumed.outcome.summary);
    assert_eq!(resumed.outcome.commit, done.outcome.commit);
    assert_eq!(project.commits().len(), 2);
}

#[test]
fn nach_gescheiterter_uebergabe_fehlt_nur_noch_die_uebergabe() {
    let mut project = Project::new();
    project.server_down = true;
    let stopped = project.run(&[PLAN, TESTS, IMPLEMENT, REVIEW], None);
    assert!(!stopped.outcome.success);
    assert!(stopped.last().unwrap().commit.is_some());
    project.server_down = false;
    let resumed = project.run(&[], stopped.last());
    assert!(resumed.outcome.success, "{}", resumed.outcome.summary);
    assert_eq!((resumed.published, resumed.checks), (1, 0));
    assert_eq!(project.commits().len(), 2);
}

#[test]
fn roadmap_aufgaben_lassen_sich_in_jedem_zustand_fortsetzen() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
    let mut project = Project::new();
    let root = project.root();
    let mut roadmap = Roadmap::new("Test", today);
    roadmap.phases = vec![Stage::new("P1", "Start", "läuft")];
    roadmap.tasks = vec![Task::new("A1", "P1", "Suche", 1.0)];
    store::save(&root, &roadmap).unwrap();
    let file = format!("{}/{}", store::DIR, store::FILE);
    project.repo().stage(&[file.as_str()]).unwrap();
    project.repo().commit("plan").unwrap();
    let status = || {
        let roadmap = store::load(&root).unwrap().unwrap();
        roadmap.task("A1").unwrap().status
    };

    let mut task = RoadmapTask::load(&root, "A1", today).unwrap();
    let stopped = project.run_task(&[PLAN, TESTS, LIMIT], None, Some(&mut task));
    // Eine Nutzungsgrenze ist kein Problem der Aufgabe.
    assert_eq!(status(), TaskStatus::InProgress);

    let broken: Work = |_| Err(FlowError::Agent("kaputt".into()));
    let mut task = RoadmapTask::resume(&root, "A1", today).unwrap();
    let blocked = project.run_task(&[broken], stopped.last(), Some(&mut task));
    assert_eq!(status(), TaskStatus::Blocked);
    assert!(RoadmapTask::load(&root, "A1", today).is_err());

    project.server_down = true;
    let mut task = RoadmapTask::resume(&root, "A1", today).unwrap();
    let unsent = project.run_task(&[IMPLEMENT, REVIEW], blocked.last(), Some(&mut task));
    assert_eq!(status(), TaskStatus::Done);
    assert!(unsent.last().unwrap().closed);

    project.server_down = false;
    let mut task = RoadmapTask::resume(&root, "A1", today).unwrap();
    let done = project.run_task(&[], unsent.last(), Some(&mut task));
    assert!(done.outcome.success, "{}", done.outcome.summary);
    assert!(project.repo().status().unwrap().is_empty());
}

#[test]
fn der_verlauf_traegt_den_zwischenstand_ueber_einen_neustart() {
    let project = Project::new();
    let stopped = project.run(&[PLAN, TESTS, LIMIT], None);
    let request = FlowRequest {
        harness: HarnessKind::Claude,
        workdir: project.root(),
        goal: "Füge eine Suche hinzu".into(),
        autonomy: Autonomy::Careful,
        publish: true,
        task: None,
        research: Some("Vorwissen".into()),
        issue: None,
        attachments: None,
        prove: false,
    };
    let mut record = FlowRecord::new("ablauf", &request, "Suche", 1);
    assert_eq!(record.resumable(), None);
    record.progress = stopped.last();
    for event in &stopped.events {
        record.apply(event, 2);
    }
    let flows = FlowStore::new(&project.dir.path().join("flows"));
    flows.save(&record).unwrap();

    let mut record = flows.load("ablauf").unwrap();
    assert_eq!(record.request(), request);
    let summary = record.summary();
    assert_eq!(summary.resume, Some(Phase::Implement));
    assert_eq!(summary.limit.unwrap().until, Some(1_800_000_000));

    let resumed = project.run(&[IMPLEMENT, REVIEW], record.progress.clone());
    record.apply(
        &FlowEvent::Resumed {
            phase: Phase::Implement,
        },
        3,
    );
    assert_eq!(record.status, SessionStatus::Running);
    assert_eq!((record.limit, &record.result), (None, &None));
    for event in &resumed.events {
        record.apply(event, 4);
    }
    assert_eq!(record.summary().resume, None);
}
