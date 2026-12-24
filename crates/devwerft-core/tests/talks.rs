//! Gespräche abarbeiten (ADR-0088): ein Durchgang vom Auftrag bis zur Freigabe,
//! mit echtem Git und einem nachgebauten Dienst.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use common::FakeHttp;
use devwerft_core::automation::work::{Desk, SECRET_SCAN};
use devwerft_core::copies::Copies;
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, FlowError,
};
use devwerft_core::forge::{
    Account, ForgeKind, InlineComment, PullRequest, Spot, Talk, TalkComment, client_for,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::HarnessKind;
use devwerft_core::review::{GitPrSource, PrSource};
use devwerft_core::talks::{
    Approval, Draft, Round, SendError, Stage, TalkStore, answer_now, changes, own_branch, place_in,
    send, view, work,
};

fn git(dir: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
    String::from_utf8_lossy(&done.stdout).trim().to_string()
}

/// Ein Server mit Pull Request 3 (Branch `suche`) und der Projektordner. Dort
/// liegt `suche` noch auf einem älteren Stand.
struct Project {
    _dir: tempfile::TempDir,
    server: PathBuf,
    root: PathBuf,
    repo: Repo,
    copies: Copies,
    head: String,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path().join("server.git");
        let root = dir.path().join("projekt");
        std::fs::create_dir_all(&server).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        git(&server, &["init", "-q", "--bare", "-b", "main"]);
        git(&root, &["init", "-q", "-b", "main"]);
        // Die Umgebung kann Signaturen verlangen, hier geht es nicht darum.
        git(&root, &["config", "commit.gpgsign", "false"]);
        git(&root, &["config", "core.autocrlf", "false"]);
        git(&root, &["config", "user.name", "T"]);
        git(&root, &["config", "user.email", "t@example.org"]);
        git(
            &root,
            &["remote", "add", "origin", server.to_str().unwrap()],
        );
        let save = |text: &str, message: &str| {
            std::fs::write(root.join("suche.txt"), text).unwrap();
            git(&root, &["add", "."]);
            git(&root, &["commit", "-qm", message]);
        };
        save("a\nb\nc\nd\n", "start");
        git(&root, &["push", "-q", "origin", "main"]);
        git(&root, &["checkout", "-qb", "suche"]);
        save("a\nb\nneu\nc\nd\n", "feat: Suche");
        save("a\nb\nneu\nc\nd\nende\n", "feat: Ende");
        git(
            &root,
            &["push", "-q", "origin", "suche", "suche:refs/pull/3/head"],
        );
        let head = git(&root, &["rev-parse", "HEAD"]);
        git(&root, &["reset", "-q", "--hard", "HEAD~1"]);
        git(&root, &["checkout", "-q", "main"]);
        let repo = Repo::open(&root).unwrap();
        let copies = Copies::new(
            dir.path().join("config/arbeitskopien.json"),
            dir.path().join("home"),
            dir.path().join("kopien"),
        );
        let project = Self {
            _dir: dir,
            server,
            root,
            repo,
            copies,
            head,
        };
        let source = GitPrSource {
            root: project.root.clone(),
            remote: "origin".into(),
            auth: None,
        };
        let diff = source.fetch(ForgeKind::GitHub, &pull()).unwrap();
        assert_eq!(diff.head_sha, project.head);
        project
    }

    fn desk(&self) -> Desk<'_> {
        let from = own_branch(&self.root, "suche", &self.head, None).unwrap();
        assert_eq!(from, "origin/suche");
        let mut desk = Desk::open_at(&self.copies, &self.repo, "PR 3", "claude", &from).unwrap();
        desk.settle().unwrap();
        assert_eq!(desk.start(), Some(self.head.as_str()));
        desk
    }

    fn store(&self) -> TalkStore {
        TalkStore::open(&self.root).unwrap()
    }

    fn on_server(&self) -> String {
        git(&self.server, &["rev-parse", "suche"])
    }

    fn push(&self, commit: &str, branch: &str) -> Result<(), String> {
        self.repo
            .push_refs(
                "origin",
                &[format!("{commit}:refs/heads/{branch}")],
                false,
                None,
            )
            .map_err(|e| e.to_string())
    }
}

fn pull() -> PullRequest {
    PullRequest {
        number: 3,
        title: "Suche".into(),
        state: "open".into(),
        draft: false,
        author: "ich".into(),
        head: "suche".into(),
        base: "main".into(),
        html_url: String::new(),
        sha: None,
    }
}

fn talk(id: &str, line: Option<u32>, says: &[(&str, bool, &str)]) -> Talk {
    Talk {
        id: id.into(),
        spot: line.map(|line| Spot {
            path: "suche.txt".into(),
            line: Some(line),
            old: false,
        }),
        resolved: false,
        can_resolve: line.is_some(),
        outdated: false,
        comments: says
            .iter()
            .map(|(id, mine, body)| TalkComment {
                id: id.to_string(),
                author: if *mine { "ich" } else { "kim" }.into(),
                mine: *mine,
                body: body.to_string(),
                created_at: String::new(),
            })
            .collect(),
        url: None,
    }
}

/// Drei Anmerkungen: zwei an Zeilen, eine allgemeine Frage.
fn round(desk: &Desk<'_>) -> Round {
    let talks = [
        talk(
            "thread:A:10",
            Some(3),
            &[("10", false, "Bitte „treffer“ statt „neu“.")],
        ),
        talk(
            "thread:B:20",
            Some(6),
            &[("20", false, "Muss das Ende weg?")],
        ),
        talk("comments:30", None, &[("30", false, "Gibt es einen Test?")]),
    ];
    Round {
        number: 3,
        title: "Suche".into(),
        branch: "suche".into(),
        harness: HarnessKind::Claude,
        stage: Stage::Working,
        at: 1,
        summary: String::new(),
        drafts: talks
            .into_iter()
            .map(|talk| Draft {
                talk,
                reply: String::new(),
                done: false,
                sent: false,
            })
            .collect(),
        worktree: Some(desk.name().into()),
        start: desk.start().map(str::to_string),
        commit: None,
        pushed: false,
        files: Vec::new(),
        checks: Vec::new(),
        hidden: Vec::new(),
    }
}

type Step = Box<dyn FnMut(&Path) -> String>;

struct Script {
    dir: PathBuf,
    steps: Vec<Step>,
    prompts: Vec<String>,
}

impl Script {
    fn new(desk: &Desk<'_>, mut steps: Vec<Step>) -> Self {
        steps.reverse();
        Self {
            dir: desk.path.clone(),
            steps,
            prompts: Vec::new(),
        }
    }
}

impl Agent for Script {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.prompts.push(step.prompt.clone());
        let mut next = self.steps.pop().expect("kein weiterer Schritt erwartet");
        Ok(AgentReply {
            success: true,
            summary: next(&self.dir),
        })
    }
}

struct Tests(PathBuf, Cell<usize>);

impl Checker for Tests {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests".into(),
            kind: CheckKind::Test,
            dir: self.0.clone(),
            program: "cargo".into(),
            args: Vec::new(),
        }]
    }
    fn run(&self, check: &Check) -> CheckResult {
        self.1.set(self.1.get() + 1);
        CheckResult {
            name: check.name.clone(),
            outcome: CheckOutcome::Passed,
            output: String::new(),
            count: None,
        }
    }
}

const REPLY: &str = r#"{"summary": "Heißt jetzt treffer.", "answers": [
  {"comment": 1, "reply": "Umbenannt.", "done": true},
  {"comment": 2, "reply": "Ja, der Export braucht es.", "done": false},
  {"comment": 3, "reply": "Noch nicht.", "done": false}]}"#;

fn fixes(text: &'static str) -> Step {
    Box::new(move |dir| {
        std::fs::write(dir.join("suche.txt"), text).unwrap();
        REPLY.into()
    })
}

fn run(project: &Project, steps: Vec<Step>) -> (Round, Vec<String>, Result<(), FlowError>) {
    let desk = project.desk();
    let mut round = round(&desk);
    let mut agent = Script::new(&desk, steps);
    let tests = Tests(desk.path.clone(), Cell::new(0));
    let done = work(
        &mut round,
        &mut agent,
        &desk,
        &tests,
        &AtomicBool::new(false),
    );
    (round, agent.prompts, done)
}

fn approve(talk: &str, reply: &str, resolve: bool) -> Approval {
    Approval {
        talk: talk.into(),
        reply: reply.into(),
        resolve,
    }
}

#[test]
fn drei_anmerkungen_in_einem_durchgang_und_nichts_geht_ungefragt_hinaus() {
    let project = Project::new();
    let (mut round, prompts, done) = run(&project, vec![fixes("a\nb\ntreffer\nc\nd\nende\n")]);
    done.unwrap();

    // Der Auftrag nennt Stelle und Text jeder Anmerkung.
    assert!(prompts[0].contains("File: suche.txt, line 3"));
    assert!(prompts[0].contains("Gibt es einen Test?"));

    // Nachgebessert und entworfen, aber beim Dienst ist nichts angekommen.
    assert_eq!(round.stage, Stage::Ready);
    assert_eq!(round.files, ["suche.txt"]);
    assert_eq!(round.summary, "Heißt jetzt treffer.");
    let replies: Vec<_> = round
        .drafts
        .iter()
        .map(|d| (d.reply.as_str(), d.done))
        .collect();
    assert_eq!(
        replies,
        [
            ("Umbenannt.", true),
            ("Ja, der Export braucht es.", false),
            ("Noch nicht.", false)
        ]
    );
    let diff = changes(&project.root, &round).unwrap();
    assert!(
        diff.contains("-neu\n+treffer\n") && !diff.contains("+ende"),
        "{diff}"
    );
    assert_eq!(project.on_server(), project.head);
    // Der Projektordner steht, wo der Mensch ihn ließ.
    assert_eq!(git(&project.root, &["branch", "--show-current"]), "main");
    assert_eq!(git(&project.root, &["status", "--porcelain"]), "");

    // Der Mensch ändert eine Antwort und lässt eine weg.
    let http = FakeHttp::with(vec![(201, "{}"), (200, r#"{"data":{}}"#), (201, "{}")]);
    let account = Account::new(ForgeKind::GitHub, None, "a");
    let forge = client_for(&account, "t", &http).unwrap();
    let store = project.store();
    let approvals = [
        approve("thread:A:10", "Danke, umbenannt.", true),
        approve("comments:30", "Folgt.", true),
    ];
    let mut pushes = 0;
    let notes = send(
        &mut round,
        &approvals,
        forge.as_ref(),
        "o/r",
        &store,
        &mut |commit, branch| {
            pushes += 1;
            assert!(http.requests.borrow().is_empty(), "erst übertragen");
            project.push(commit, branch)
        },
    )
    .unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(pushes, 1);
    assert_eq!(Some(project.on_server()), round.commit);
    assert!(http.request(0).body.unwrap().contains("Danke, umbenannt."));
    assert!(http.request(1).url.ends_with("/graphql"));
    assert!(http.request(2).url.ends_with("/issues/3/comments"));
    let sent: Vec<_> = round.drafts.iter().map(|d| d.sent).collect();
    assert_eq!(sent, [true, false, true]);
    // Allgemeine Kommentare kann kein Dienst erledigen, DEVwerft merkt es sich.
    let answered = store.pull(3).unwrap().answered;
    assert_eq!(answered.get("comments:30").map(String::as_str), Some("30"));
}

#[test]
fn ein_zweiter_anlauf_sendet_nichts_doppelt() {
    let project = Project::new();
    let (mut round, _, done) = run(&project, vec![fixes("a\nb\ntreffer\nc\nd\nende\n")]);
    done.unwrap();
    let store = project.store();
    let account = Account::new(ForgeKind::GitHub, None, "a");
    let approvals = [
        approve("thread:A:10", "Eins.", false),
        approve("thread:B:20", "Zwei.", false),
    ];
    // Der Push scheitert: Dann behauptet auch keine Antwort das Gegenteil.
    let http = FakeHttp::with(vec![(201, "{}"), (500, r#"{"message":"kaputt"}"#)]);
    let forge = client_for(&account, "t", &http).unwrap();
    let mut refuse = |_: &str, _: &str| Err("abgelehnt".to_string());
    let failed = send(
        &mut round,
        &approvals,
        forge.as_ref(),
        "o/r",
        &store,
        &mut refuse,
    );
    assert!(matches!(failed, Err(SendError::Push(_))));
    assert!(http.requests.borrow().is_empty());

    // Jetzt klappt der Push, aber nur die erste Antwort.
    let pushes = RefCell::new(0);
    let mut push = |_: &str, _: &str| {
        *pushes.borrow_mut() += 1;
        Ok(())
    };
    let failed = send(
        &mut round,
        &approvals,
        forge.as_ref(),
        "o/r",
        &store,
        &mut push,
    );
    assert!(failed.unwrap_err().to_string().contains("kaputt"));

    // Nach einem Neustart der App geht es dort weiter.
    let mut round = store.pull(3).unwrap().round.unwrap();
    assert!(round.pushed && round.drafts[0].sent && !round.drafts[1].sent);
    let http = FakeHttp::with(vec![(201, "{}")]);
    let forge = client_for(&account, "t", &http).unwrap();
    send(
        &mut round,
        &approvals,
        forge.as_ref(),
        "o/r",
        &store,
        &mut push,
    )
    .unwrap();
    assert_eq!(*pushes.borrow(), 1);
    assert_eq!(http.requests.borrow().len(), 1);
    assert!(http.request(0).body.unwrap().contains("Zwei."));
}

#[test]
fn nur_antworten_ohne_aenderung_am_code() {
    let project = Project::new();
    let (mut round, _, done) = run(&project, vec![Box::new(|_| REPLY.into())]);
    done.unwrap();
    assert_eq!((round.commit.as_ref(), round.files.len()), (None, 0));
    assert_eq!(changes(&project.root, &round).unwrap(), "");
    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::GitHub, None, "a");
    let forge = client_for(&account, "t", &http).unwrap();
    let store = project.store();
    let mut push = |_: &str, _: &str| panic!("nichts zu übertragen");
    // Leer gelassen heißt: keine Antwort.
    let nothing = [approve("thread:A:10", " ", false)];
    send(
        &mut round,
        &nothing,
        forge.as_ref(),
        "o/r",
        &store,
        &mut push,
    )
    .unwrap();
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn zugangsdaten_verlassen_den_rechner_nicht() {
    let project = Project::new();
    // Zur Laufzeit zusammengesetzt, damit kein Scanner das Repository meldet.
    let secret = || -> Step {
        Box::new(|dir| {
            let key = format!("AKIA{}", "ABCDEFGHIJKLMNOP");
            std::fs::write(dir.join("suche.txt"), format!("key = \"{key}\"\n")).unwrap();
            REPLY.into()
        })
    };
    let (mut round, prompts, done) = run(&project, vec![secret(), secret()]);
    done.unwrap();
    assert_eq!(prompts.len(), 2, "eine Runde Nachbessern");
    assert!(round.leaks(), "{:?}", round.checks);
    assert_eq!(round.checks[0].name, SECRET_SCAN);
    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::GitHub, None, "a");
    let forge = client_for(&account, "t", &http).unwrap();
    let refused = send(
        &mut round,
        &[],
        forge.as_ref(),
        "o/r",
        &project.store(),
        &mut |_, _| panic!("darf nicht übertragen"),
    );
    assert!(matches!(refused, Err(SendError::Secrets)));
}

#[cfg(unix)]
#[test]
fn lehnt_ein_hook_ab_bessert_der_agent_nach() {
    use std::os::unix::fs::PermissionsExt;
    let project = Project::new();
    let hook = project.root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        "#!/bin/sh\nif grep -q schlecht suche.txt; then echo 'Wort verboten' >&2; exit 1; fi\n",
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (round, prompts, done) = run(
        &project,
        vec![
            fixes("schlecht\n"),
            Box::new(|dir| {
                std::fs::write(dir.join("suche.txt"), "gut\n").unwrap();
                "Wort ersetzt.".into()
            }),
        ],
    );
    done.unwrap();
    assert!(prompts[1].contains("Wort verboten"));
    assert!(round.commit.is_some());
    assert_eq!(round.drafts[0].reply, "Umbenannt.", "Antworten bleiben");

    let (_, _, done) = run(&project, vec![fixes("schlecht\n"), fixes("schlecht\n")]);
    assert!(matches!(done, Err(FlowError::Hook { .. })), "{done:?}");
}

#[test]
fn ein_fremdes_repository_wird_erkannt() {
    let project = Project::new();
    // Den Branch gibt es hier nicht, oder er heißt nur zufällig gleich.
    let head = project.head.as_str();
    for branch in ["patch-1", "main"] {
        let err = own_branch(&project.root, branch, head, None).unwrap_err();
        assert!(err.contains("anderen Repository"), "{branch}: {err}");
    }
    for branch in ["a b", "a..b", "a:b", ""] {
        let err = own_branch(&project.root, branch, head, None).unwrap_err();
        assert!(err.contains("Ungültiger Branch-Name"), "{branch}: {err}");
    }
}

#[test]
fn befunde_landen_an_zeilen_aus_dem_geholten_diff() {
    let project = Project::new();
    let finding = |line| InlineComment {
        path: "suche.txt".into(),
        line,
        body: "x".into(),
    };
    let all = [finding(3), finding(4), finding(6), finding(50)];
    let placed = place_in(&project.root, 3, &project.head, &all).unwrap();
    let lines: Vec<_> = placed.iter().map(|c| (c.line, c.old_line)).collect();
    assert_eq!(lines, [(3, None), (4, Some(3)), (6, None)]);
    assert!(place_in(&project.root, 3, "--output=x", &all).is_err());
    assert!(place_in(&project.root, 99, &project.head, &all).is_err());
    assert_eq!(place_in(&project.root, 99, "", &[]).unwrap(), []);
}

#[test]
fn was_offen_ist() {
    let mine = |id, body| (id, true, body);
    let theirs = |id, body| (id, false, body);
    let mut resolved = talk("erledigt", Some(1), &[theirs("1", "x")]);
    resolved.resolved = true;
    let mut bot = talk("bot", None, &[theirs("8", "Vorschau")]);
    bot.comments[0].author = "netlify[bot]".into();
    let talks = vec![
        talk("frage", Some(1), &[theirs("1", "x")]),
        talk("beantwortet", Some(1), &[theirs("2", "x"), mine("3", "y")]),
        talk(
            "nachgefragt",
            Some(1),
            &[theirs("4", "x"), mine("5", "y"), theirs("6", "z")],
        ),
        resolved,
        talk("übersicht", None, &[mine("7", "### Review")]),
        bot,
        talk("befund", Some(2), &[mine("9", "🔴 Fehler")]),
        talk("gemerkt", None, &[theirs("10", "x")]),
        talk("neuer", None, &[theirs("12", "x")]),
    ];
    let answered: HashMap<String, String> = [("gemerkt", "10"), ("neuer", "11")]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
    let states = |own| -> Vec<(String, bool, bool)> {
        view(talks.clone(), &answered, own)
            .into_iter()
            .map(|v| (v.talk.id, v.open, v.chosen))
            .collect()
    };
    let expected = [
        ("frage", true, true),
        ("beantwortet", false, false),
        ("nachgefragt", true, true),
        ("erledigt", false, false),
        ("bot", true, false),
        ("befund", true, true),
        ("gemerkt", false, false),
        ("neuer", true, true),
    ]
    .map(|(id, open, chosen)| (id.to_string(), open, chosen));
    assert_eq!(states(true), expected);
    // Bei fremden Pull Requests sind meine Befunde Sache der anderen.
    assert!(!states(false)[5].2);
}

#[test]
fn laesst_sich_ein_gespraech_nicht_aufloesen_steht_die_antwort_trotzdem() {
    let project = Project::new();
    let http = FakeHttp::with(vec![(201, "{}"), (403, r#"{"message":"nein"}"#)]);
    let account = Account::new(ForgeKind::GitHub, None, "a");
    let forge = client_for(&account, "t", &http).unwrap();
    let store = project.store();
    let thread = talk("thread:A:10", Some(3), &[("10", false, "x")]);
    let note = answer_now(3, &thread, "Ja.", true, forge.as_ref(), "o/r", &store);
    assert!(note.unwrap().unwrap().contains("suche.txt"));
    assert!(store.pull(3).unwrap().answered.contains_key("thread:A:10"));
}

#[test]
fn der_speicher_behaelt_beantwortetes_und_meldet_schaeden() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("talks.json");
    let store = TalkStore::at(file.clone());
    assert_eq!(store.harness().unwrap(), None);
    let project = Project::new();
    let desk = project.desk();
    store.put(&round(&desk)).unwrap();
    assert_eq!(store.harness().unwrap(), Some(HarnessKind::Claude));
    assert_eq!(store.rounds().unwrap().len(), 1);
    store.drop_round(3).unwrap();
    assert!(store.rounds().unwrap().is_empty());
    for number in 1..=205 {
        store
            .answered(number, &talk("a", None, &[("1", false, "x")]))
            .unwrap();
    }
    assert!(store.pull(1).unwrap().answered.is_empty());
    assert_eq!(store.pull(205).unwrap().answered.len(), 1);
    // Mit dem Durchgang sind auch seine Antworten weg, doppelt geht nichts hinaus.
    store.put(&round(&desk)).unwrap();
    std::fs::write(&file, "{").unwrap();
    assert!(store.rounds().unwrap().is_empty());
    assert!(store.pull(205).unwrap().answered.is_empty());
    let kept = devwerft_core::damaged::list(&[dir.path().into()]);
    assert_eq!(std::fs::read_to_string(&kept[0].copy).unwrap(), "{");
    // Lässt sie sich gar nicht lesen, bleibt es ein Fehler.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(store.pull(1).is_err());
}
