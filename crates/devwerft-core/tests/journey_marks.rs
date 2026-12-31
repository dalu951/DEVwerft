//! Stände benennen und merken (ADR-0130), mit echtem Git und echten Datenkopien.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Journey, JourneyStore, Mark, NewJourney, Savepoint, outlook, published, remember,
};
use devwerft_core::project::{NewProject, ProjectKind, StarterTemplate, Template, create_project};
use devwerft_core::publish::Release;
use devwerft_core::vault::Vault;
use rusqlite::Connection;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Product {
    _dir: TempDir,
    root: PathBuf,
    store: JourneyStore,
    vault: Vault,
}

impl Product {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let request = NewProject {
            kind: ProjectKind::App,
            parent: dir.path().to_path_buf(),
            name: "Rezepte".into(),
            starter: StarterTemplate::WebData,
            design: None,
        };
        let runner = devwerft_core::care::SystemDirRunner;
        let root = create_project(&request, &runner, None, &Template::game_studios())
            .unwrap()
            .path;
        let request = NewJourney {
            project: root.clone(),
            name: "Rezepte".into(),
            idea: "Rezepte sammeln".into(),
            harness: HarnessKind::Claude,
            language: "de".into(),
            trust: true,
            hooks: false,
            helper: None,
        };
        let store = JourneyStore::new(&dir.path().join("journeys.json"));
        store.put(&Journey::new(request, "main", 1)).unwrap();
        fs::create_dir_all(root.join("data")).unwrap();
        Connection::open(root.join("data/app.sqlite"))
            .unwrap()
            .execute("CREATE TABLE entries (title TEXT)", [])
            .unwrap();
        Self {
            vault: Vault::new(&dir.path().join("kopien"), &root),
            root,
            store,
            _dir: dir,
        }
    }

    fn commit(&self, text: &str) -> String {
        fs::write(self.root.join("schritt.txt"), text).unwrap();
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "-qm", text]);
        git(&self.root, &["rev-parse", "HEAD"])
    }

    fn step(&self, label: &str, at: i64) -> String {
        let commit = self.commit(label);
        self.store
            .update(&self.root, |j| j.savepoint(at, &commit, label))
            .unwrap();
        commit
    }

    /// Ein neuer Eintrag und danach die Kopie, die vor jeder Arbeit entsteht.
    fn write(&self, title: &str) -> String {
        Connection::open(self.root.join("data/app.sqlite"))
            .unwrap()
            .execute("INSERT INTO entries VALUES (?1)", [title])
            .unwrap();
        self.vault
            .keep(&self.root.join("data"))
            .unwrap()
            .unwrap()
            .id
    }

    fn mark(&self, commit: &str, name: &str, starred: bool) -> Result<(), String> {
        let mark = Mark {
            commit: commit.into(),
            name: name.into(),
            starred,
        };
        remember(&self.store, &self.root, &mark, &self.vault)
    }

    fn journey(&self) -> Journey {
        self.store.get(&self.root).unwrap().unwrap()
    }

    fn state(&self, commit: &str) -> Option<Savepoint> {
        let states = self.journey().savepoints;
        states.into_iter().find(|s| s.commit == commit)
    }
}

#[test]
fn ein_gemerkter_stand_ueberlebt_alles_spaetere_samt_seinen_daten() {
    let p = Product::new();
    let party = p.step("Einkaufsliste", 1);
    let copy = p.write("Limonade");
    p.mark(&party, " Vor dem  Sommerfest ", true).unwrap();
    let state = p.state(&party).unwrap();
    assert_eq!(state.shown(), "Vor dem Sommerfest");
    assert_eq!(state.copy.as_deref(), Some(copy.as_str()));

    let next = chrono::Utc::now().timestamp() + 1;
    p.step("Danach", next);
    for nr in 0..33 {
        p.write(&nr.to_string());
    }
    p.store
        .update(&p.root, |j| {
            for nr in 0..60 {
                j.savepoint(next + nr, &format!("{nr:040x}"), "Schritt");
            }
        })
        .unwrap();
    let states = p.journey().savepoints;
    assert_eq!(states.len(), 51);
    assert_eq!(states.last().unwrap().commit, party);

    // Zur Wahl stehen acht Kopien, und die gemerkte immer dazu.
    let look = outlook(&p.journey(), &party, &p.vault).unwrap();
    assert_eq!(look.copies.len(), 9);
    let own: Vec<_> = look.copies.iter().filter(|c| c.own).collect();
    assert_eq!((own.len(), &own[0].id, own[0].entries), (1, &copy, Some(1)));

    // Umbenennen behält die Kopie, Loslassen gibt sie frei.
    p.mark(&party, "Fest", true).unwrap();
    assert_eq!(p.state(&party).unwrap().copy, Some(copy));
    p.mark(&party, "Fest", false).unwrap();
    let state = p.state(&party).unwrap();
    assert_eq!((state.copy.clone(), state.shown()), (None, "Fest"));
    assert!(p.vault.list().iter().all(|c| !c.held));
}

#[test]
fn ein_frueherer_stand_bekommt_die_daten_von_damals() {
    let p = Product::new();
    let old = p.step("Eins", 1);
    p.write("damals");
    let then = p.write("kurz davor");
    let next = p.vault.list()[0].at;
    p.step("Zwei", next);
    // Die Uhr der Kopien geht in Sekunden, danach ist es sicher später.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.write("später");
    p.mark(&old, "", true).unwrap();
    let state = p.state(&old).unwrap();
    assert_eq!((state.copy, state.name), (Some(then), None));
}

#[test]
fn unbekannte_staende_lassen_sich_nicht_merken() {
    let p = Product::new();
    p.step("Eins", 1);
    assert!(p.mark("0123456789", "x", true).is_err());
    assert!(p.vault.list().is_empty());
}

#[test]
fn veroeffentlichtes_ist_gekennzeichnet_auch_mit_commits_dahinter() {
    let p = Product::new();
    let one = p.step("Eins", 1);
    let plan = p.commit("chore: Plan");
    let two = p.step("Zwei", 2);
    p.step("Drei", 3);
    let release = |at, commit: &str| Release {
        at,
        commit: commit.into(),
    };
    let releases = [
        release(9, &two),
        release(8, &one),
        release(5, &plan),
        release(4, "--all"),
        release(3, "0123456789"),
    ];
    let found = published(&p.journey(), &releases);
    assert_eq!(found, [(one, 8), (two, 9)].into());
}

#[test]
fn alte_staende_oeffnen_sich_unveraendert() {
    let text = r#"{"commit":"abcdef1","label":"Suche","at":7}"#;
    let state: Savepoint = serde_json::from_str(text).unwrap();
    assert_eq!((state.shown(), state.starred), ("Suche", false));
    assert_eq!(serde_json::to_string(&state).unwrap(), text);
}

#[test]
fn derselbe_commit_steht_nie_zweimal_in_der_liste() {
    let p = Product::new();
    let one = p.step("Eins", 1);
    p.mark(&one, "Fest", true).unwrap();
    p.step("Zwei", 2);
    p.store
        .update(&p.root, |j| j.savepoint(3, &one, "Eins"))
        .unwrap();
    let states = p.journey().savepoints;
    assert_eq!(states.len(), 2);
    assert_eq!((states[0].shown(), states[0].at), ("Fest", 3));
}
