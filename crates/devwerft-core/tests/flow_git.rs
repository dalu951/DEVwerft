//! Git-Seite des geführten Ablaufs mit echten Repositorys.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::FakeHttp;
use devwerft_core::flow::{
    Delivery, ForgeDelivery, GitWorkspace, RoadmapTask, TaskTracker, Workspace,
};
use devwerft_core::forge::{AccountStore, ForgeError, Method, SecretStore, UreqClient};
use devwerft_core::git::Repo;
use devwerft_core::roadmap::{Phase, Roadmap, Task, TaskStatus, store};

fn repo_with_commit(dir: &Path) -> Repo {
    let repo = Repo::init(dir).unwrap();
    repo.set_identity("Test", "test@example.org").unwrap();
    fs::write(dir.join("README.md"), "hallo\n").unwrap();
    repo.stage(&["README.md"]).unwrap();
    repo.commit("init").unwrap();
    repo
}

#[test]
fn branch_nur_bei_sauberem_stand_und_mit_eindeutigem_namen() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repo_with_commit(dir.path());
    let base = repo.info().unwrap().head_branch;
    let mut ws = GitWorkspace::open(dir.path()).unwrap();

    fs::write(dir.path().join("offen.txt"), "x").unwrap();
    let err = ws.start_branch("devwerft/suche").unwrap_err();
    assert!(err.to_string().contains("ungespeicherte Änderungen"));
    fs::remove_file(dir.path().join("offen.txt")).unwrap();

    let (first, first_base) = ws.start_branch("devwerft/suche").unwrap();
    assert_eq!(first, "devwerft/suche");
    assert_eq!(first_base, base);
    let (second, second_base) = ws.start_branch("devwerft/suche").unwrap();
    assert_eq!(second, "devwerft/suche-2");
    assert_eq!(second_base.as_deref(), Some("devwerft/suche"));
}

#[test]
fn committet_alle_aenderungen_auch_neue_ordner() {
    let dir = tempfile::tempdir().unwrap();
    repo_with_commit(dir.path());
    let mut ws = GitWorkspace::open(dir.path()).unwrap();
    ws.start_branch("devwerft/x").unwrap();
    fs::create_dir_all(dir.path().join("src/neu")).unwrap();
    fs::write(dir.path().join("src/neu/a.rs"), "#[test]\nfn a() {}\n").unwrap();
    fs::remove_file(dir.path().join("README.md")).unwrap();

    let mut changed = ws.changed_files().unwrap();
    changed.sort();
    assert_eq!(changed, ["README.md", "src/neu/a.rs"]);
    assert_eq!(
        ws.read_file("src/neu/a.rs").as_deref(),
        Some("#[test]\nfn a() {}\n")
    );
    assert_eq!(ws.read_file("../geheim"), None);

    let id = ws.commit_all("feat: neu").unwrap();
    assert_eq!(id.len(), 40);
    assert!(ws.changed_files().unwrap().is_empty());
    let log = Repo::open(dir.path()).unwrap().log(1).unwrap();
    assert_eq!(log[0].summary, "feat: neu");
}

#[test]
fn design_kommt_aus_dem_projekt_und_zieht_nach() {
    use devwerft_core::design::{DesignChoice, write};
    let dir = tempfile::tempdir().unwrap();
    repo_with_commit(dir.path());
    let mut ws = GitWorkspace::open(dir.path()).unwrap();
    assert_eq!(ws.design_brief(), None);
    ws.refresh_design().unwrap();

    write(dir.path(), &DesignChoice::default()).unwrap();
    assert!(ws.design_brief().unwrap().contains("design/tokens.css"));
    let file = dir.path().join("design/design.json");
    let json = fs::read_to_string(&file).unwrap();
    fs::write(&file, json.replace("#2563eb", "#15803d")).unwrap();
    ws.refresh_design().unwrap();
    let css = fs::read_to_string(dir.path().join("design/tokens.css")).unwrap();
    assert!(css.contains("--color-primary: #15803d;"));
    fs::write(&file, "kaputt").unwrap();
    assert!(ws.refresh_design().is_err());
}

struct NoSecrets;
impl SecretStore for NoSecrets {
    fn get(&self, _: &str) -> Result<Option<String>, ForgeError> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), ForgeError> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), ForgeError> {
        Ok(())
    }
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

#[test]
fn uebergabe_ohne_remote_bleibt_lokal_und_mit_remote_wird_gepusht() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let bare = dir.path().join("server.git");
    fs::create_dir_all(&work).unwrap();
    repo_with_commit(&work);
    git(&work, &["switch", "-q", "-c", "devwerft/x"]);
    let http = UreqClient::default();
    let secrets = NoSecrets;
    let mut delivery = ForgeDelivery {
        cancel: Default::default(),
        root: work.clone(),
        accounts: AccountStore::new(&dir.path().join("accounts.json"), &secrets),
        http: &http,
    };

    let local = delivery
        .publish("devwerft/x", Some("main"), "Titel", "Text")
        .unwrap();
    assert_eq!(local.pr_url, None);
    assert!(local.note.contains("bleibt lokal"));

    git(dir.path(), &["init", "-q", "--bare", "server.git"]);
    git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
    let pushed = delivery
        .publish("devwerft/x", Some("main"), "Titel", "Text")
        .unwrap();
    assert_eq!(pushed.pr_url, None);
    assert!(pushed.note.contains("gepusht"), "{}", pushed.note);
    let heads = Command::new("git")
        .args(["branch", "--list", "devwerft/x"])
        .current_dir(&bare)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&heads.stdout).contains("devwerft/x"));
}

struct Token;
impl SecretStore for Token {
    fn get(&self, _: &str) -> Result<Option<String>, ForgeError> {
        Ok(Some("t".into()))
    }
    fn set(&self, _: &str, _: &str) -> Result<(), ForgeError> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), ForgeError> {
        Ok(())
    }
}

#[test]
fn passendes_konto_oeffnet_den_pull_request() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let bare = dir.path().join("server.git");
    fs::create_dir_all(&work).unwrap();
    repo_with_commit(&work);
    git(dir.path(), &["init", "-q", "--bare", "server.git"]);
    git(&work, &["switch", "-q", "-c", "devwerft/x"]);
    git(
        &work,
        &["remote", "add", "origin", "https://github.com/d/r.git"],
    );
    // Der Push landet lokal, die Adresse bleibt die von GitHub.
    let rewrite = format!("url.{}.pushInsteadOf", bare.display());
    git(&work, &["config", &rewrite, "https://github.com/d/r.git"]);
    let accounts = dir.path().join("accounts.json");
    fs::write(
        &accounts,
        r#"[{"id":"gitlab.com/d","kind":"gitlab","base_url":null},{"id":"github.com/d","kind":"git-hub","base_url":null}]"#,
    )
    .unwrap();
    let body = r#"{"number":5,"title":"Suche","state":"open","draft":false,"user":{"login":"d"},
        "head":{"ref":"devwerft/x"},"base":{"ref":"main"},"html_url":"https://github.com/d/r/pull/5"}"#;
    let http = FakeHttp::with(vec![(201, body)]);
    let secrets = Token;
    let mut delivery = ForgeDelivery {
        cancel: Default::default(),
        root: work.clone(),
        accounts: AccountStore::new(&accounts, &secrets),
        http: &http,
    };

    let report = delivery
        .publish("devwerft/x", Some("main"), "Suche", "## Plan")
        .unwrap();
    assert_eq!(
        report.pr_url.as_deref(),
        Some("https://github.com/d/r/pull/5")
    );
    assert!(report.note.contains("#5"));
    let req = http.request(0);
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, "https://api.github.com/repos/d/r/pulls");
    let sent: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["head"], "devwerft/x");
    assert_eq!(sent["base"], "main");
}

fn day() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
}

#[test]
fn roadmap_aufgabe_wird_im_repository_fortgeschrieben() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repo_with_commit(dir.path());
    let mut roadmap = Roadmap::new("Demo", day());
    roadmap.phases = vec![Phase::new("M1", "Fundament", "App startet")];
    let mut t2 = Task::new("T2", "M1", "CI einrichten", 2.0);
    t2.depends_on = vec!["T1".into()];
    roadmap.tasks = vec![Task::new("T1", "M1", "Suche bauen", 3.0), t2];
    store::save(dir.path(), &roadmap).unwrap();
    repo.stage(&[".devwerft/roadmap.json"]).unwrap();
    repo.commit("Roadmap").unwrap();

    let waiting = RoadmapTask::load(dir.path(), "T2", day()).err().unwrap();
    assert!(waiting.to_string().contains("nicht bereit"));

    let mut task = RoadmapTask::load(dir.path(), "T1", day()).unwrap();
    assert_eq!(task.title(), "Suche bauen");
    assert!(task.branch().starts_with("roadmap/t1-"));
    assert!(task.brief().contains("Roadmap-Task: T1"));
    assert_eq!(task.own_files(), [".devwerft/roadmap.json"]);

    task.started("roadmap/t1-suche-bauen").unwrap();
    let saved = store::load(dir.path()).unwrap().unwrap();
    assert_eq!(saved.task("T1").unwrap().status, TaskStatus::InProgress);
    assert_eq!(
        saved.task("T1").unwrap().branch.as_deref(),
        Some("roadmap/t1-suche-bauen")
    );

    task.finished("abc1234").unwrap();
    let saved = store::load(dir.path()).unwrap().unwrap();
    let t1 = saved.task("T1").unwrap();
    assert_eq!(t1.status, TaskStatus::Done);
    assert_eq!(t1.evidence[0].reference, "abc1234");

    let mut other = RoadmapTask::load(dir.path(), "T2", day()).unwrap();
    other.blocked("Agent kommt nicht weiter");
    let saved = store::load(dir.path()).unwrap().unwrap();
    assert_eq!(saved.task("T2").unwrap().status, TaskStatus::Blocked);
}

#[test]
fn konfliktzeichen_fallen_auch_in_eigenen_commits_des_agenten_auf() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repo_with_commit(dir.path());
    let mut ws = GitWorkspace::open(dir.path()).unwrap();
    ws.start_branch("devwerft/x").unwrap();
    let start = ws.head().unwrap();
    let conflict = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n";
    fs::write(dir.path().join("a.rs"), conflict).unwrap();
    repo.stage(&["a.rs"]).unwrap();
    repo.commit("feat: a").unwrap();
    fs::write(dir.path().join("b.rs"), conflict).unwrap();
    let found = ws.leftovers_since(&start);
    let places: Vec<_> = found.iter().map(|l| (l.path.as_str(), l.line)).collect();
    assert_eq!(places, [("a.rs", 1), ("b.rs", 1)]);
}
