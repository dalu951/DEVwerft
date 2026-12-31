//! Zurück zu einem gesicherten Stand mit Code, Daten und Plan (ADR-0069). Das
//! Produkt ist echt und führt seine Umstellungen selbst aus.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use chrono::NaiveDate;
use devwerft_core::care::SystemDirRunner;
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    DataChoice, Journey, LogKind, NewJourney, Outlook, Stage, Status, Trip, outlook, travel,
};
use devwerft_core::project::{NewProject, ProjectKind, StarterTemplate, Template, create_project};
use devwerft_core::roadmap::{self, Phase, Roadmap, Task, TaskStatus, store};
use devwerft_core::trial::{KEPT, Report, Route, Step, keep, kept};
use devwerft_core::vault::{Vault, now};
use rusqlite::Connection;
use tempfile::TempDir;

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Product {
    dir: TempDir,
    journey: Journey,
    vault: Vault,
}

impl Product {
    /// Drei Schritte: Der zweite ändert die Datenbank, der dritte nur die Seite.
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let request = NewProject {
            kind: ProjectKind::App,
            parent: dir.path().to_path_buf(),
            name: "Rezepte".into(),
            starter: StarterTemplate::WebData,
            design: None,
        };
        let root = create_project(&request, &SystemDirRunner, None, &Template::game_studios())
            .unwrap()
            .path;
        git(&root, &["config", "user.name", "Test"]);
        git(&root, &["config", "user.email", "test@example.org"]);
        let base = git(&root, &["branch", "--show-current"]);
        let mut plan = Roadmap::new("Plan", day());
        plan.phases.push(Phase::new("p", "Bauen", "läuft"));
        for title in ["Eintragen", "Zutaten", "Drucken"] {
            let id = format!("T-00{}", plan.tasks.len() + 1);
            plan.tasks.push(Task::new(&id, "p", title, 2.0));
        }
        store::save(&root, &plan).unwrap();
        let mut journey = Journey::new(
            NewJourney {
                project: root.clone(),
                name: "Rezepte".into(),
                idea: "Rezepte sammeln".into(),
                harness: HarnessKind::Claude,
                language: "de".into(),
                trust: true,
                hooks: false,
                helper: None,
            },
            &base,
            1,
        );
        journey.stage = Stage::Live;
        journey.status = Status::Idle;
        let vault = Vault::new(&dir.path().join("kopien"), &root);
        let mut product = Self {
            dir,
            journey,
            vault,
        };
        product.step(1, "public/eins.js", "1");
        product.start();
        product.write("Suppe");
        product.attach("suppe", b"Foto\r\nder Suppe\0");
        product.vault.keep(&product.data()).unwrap();
        product.step(
            2,
            "migrations/0002_zutaten.sql",
            "ALTER TABLE entries ADD COLUMN zutaten TEXT NOT NULL DEFAULT '';",
        );
        product.start();
        product.write("Kuchen");
        fs::remove_file(product.files().join("suppe")).unwrap();
        product.attach("kuchen", b"Foto vom Kuchen");
        product.step(3, "public/drei.js", "3");
        product
    }

    fn root(&self) -> PathBuf {
        self.journey.project.clone()
    }

    fn data(&self) -> PathBuf {
        self.root().join("data")
    }

    fn step(&mut self, number: usize, file: &str, text: &str) {
        let root = self.root();
        fs::write(root.join(file), text).unwrap();
        store::update(&root, |plan| {
            plan.tasks[number - 1].status = TaskStatus::Done;
            Ok(())
        })
        .unwrap();
        git(&root, &["add", "-A"]);
        let message = format!("feat: Schritt {number}\n\nRoadmap-Task: T-00{number}");
        git(&root, &["commit", "-qm", &message]);
        let commit = git(&root, &["rev-parse", "HEAD"]);
        self.journey
            .savepoint(number as i64, &commit, &format!("Schritt {number}"));
    }

    /// Öffnet die Datenbank mit dem Code des Produkts, wie beim Start.
    fn start(&self) {
        let out = Command::new("node")
            .args([
                "--disable-warning=ExperimentalWarning",
                "--input-type=module",
                "-e",
                "const { openDatabase } = await import('./server/db.js'); \
                 openDatabase('data', 'migrations').close();",
            ])
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn open(&self) -> Connection {
        Connection::open(self.data().join("app.sqlite")).unwrap()
    }

    fn write(&self, title: &str) {
        self.open()
            .execute(
                "INSERT INTO entries (id, title, created_at) VALUES (?1, ?1, '')",
                [title],
            )
            .unwrap();
    }

    fn files(&self) -> PathBuf {
        self.data().join("files")
    }

    fn attach(&self, id: &str, content: &[u8]) {
        fs::create_dir_all(self.files()).unwrap();
        fs::write(self.files().join(id), content).unwrap();
    }

    /// Welche Fotos und Dateien daliegen (ADR-0153).
    fn attached(&self) -> Vec<(String, Vec<u8>)> {
        let found = fs::read_dir(self.files()).unwrap().map(Result::unwrap);
        found
            .map(|e| {
                let name = e.file_name().into_string().unwrap();
                (name, fs::read(e.path()).unwrap())
            })
            .collect()
    }

    fn titles(&self) -> Vec<String> {
        let db = self.open();
        let mut rows = db
            .prepare("SELECT title FROM entries ORDER BY rowid")
            .unwrap();
        rows.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn plan(&self) -> String {
        store::load(&self.root())
            .unwrap()
            .unwrap()
            .tasks
            .iter()
            .map(|t| {
                if t.status == TaskStatus::Done {
                    'x'
                } else {
                    'o'
                }
            })
            .collect()
    }

    fn commit(&self, label: &str) -> String {
        let found = self.journey.savepoints.iter().rev();
        found
            .into_iter()
            .find(|s| s.label == label)
            .unwrap()
            .commit
            .clone()
    }

    fn look(&self, label: &str) -> Outlook {
        outlook(&self.journey, &self.commit(label), &self.vault).unwrap()
    }

    fn go(&mut self, label: &str, data: DataChoice, leave_out: bool) -> Result<(), String> {
        let trip = Trip {
            commit: self.commit(label),
            data,
            leave_out,
        };
        travel(&mut self.journey, &trip, &self.vault, day(), 99)
    }
}

#[test]
fn code_daten_und_plan_gehen_gemeinsam_zurueck_und_wieder_vor() {
    let mut p = Product::new();
    let look = p.look("Schritt 1");
    assert_eq!(look.undone, ["Zutaten", "Drucken"]);
    assert!(!look.keep_fits, "der alte Code kennt die neue Form nicht");
    assert_eq!(look.now.unwrap().entries, Some(2));
    assert_eq!(look.copies.len(), 1);
    assert_eq!(p.titles(), ["Suppe", "Kuchen"], "Nachsehen ändert nichts");

    p.go("Schritt 1", look.proposal, false).unwrap();
    assert!(!p.root().join("migrations/0002_zutaten.sql").exists());
    assert_eq!(p.titles(), ["Suppe"]);
    let soup = ("suppe".to_string(), b"Foto\r\nder Suppe\0".to_vec());
    assert_eq!(p.attached(), [soup]);
    assert_eq!(p.plan(), "xoo");
    assert_eq!(git(&p.root(), &["status", "--porcelain"]), "");
    assert_eq!(p.journey.stage, Stage::Build);
    assert_eq!(p.journey.status, Status::Paused);
    assert_eq!(p.journey.log[0].kind, LogKind::Restored);
    // Das Produkt startet mit diesen Daten.
    p.start();

    // Und wieder vor: Die Einträge von vorhin sind noch da.
    let look = p.look("Schritt 3");
    p.go("Schritt 3", look.proposal, false).unwrap();
    assert!(p.root().join("public/drei.js").exists());
    assert_eq!(p.titles(), ["Suppe", "Kuchen"]);
    let cake = ("kuchen".to_string(), b"Foto vom Kuchen".to_vec());
    assert_eq!(p.attached(), [cake]);
    assert_eq!(p.plan(), "xxx");
    p.start();
}

#[test]
fn passende_daten_bleiben_und_der_abgleich_mit_git_dreht_nichts_zurueck() {
    let mut p = Product::new();
    p.write("Brot");
    let look = p.look("Schritt 2");
    assert_eq!(look.undone, ["Drucken"]);
    assert!(look.keep_fits);
    assert_eq!(look.proposal, DataChoice::Keep);
    p.go("Schritt 2", look.proposal, false).unwrap();
    assert_eq!(p.titles(), ["Suppe", "Kuchen", "Brot"]);
    assert_eq!(p.plan(), "xxo");
    roadmap::refresh(&p.root(), Vec::new(), day()).unwrap();
    assert_eq!(p.plan(), "xxo");
    git(&p.root(), &["commit", "-qam", "chore: Termine"]);
    p.go("Schritt 3", DataChoice::Keep, false).unwrap();
    roadmap::refresh(&p.root(), Vec::new(), day()).unwrap();
    assert_eq!(p.plan(), "xxx");
}

#[test]
fn spaetere_schritte_lassen_sich_weglassen() {
    let mut p = Product::new();
    p.go("Schritt 2", DataChoice::Keep, true).unwrap();
    assert_eq!(p.plan(), "xx");
    assert_eq!(p.journey.stage, Stage::Live);
    assert_eq!(p.journey.status, Status::Idle);
}

#[test]
fn ein_laufendes_produkt_wird_nicht_unter_den_fuessen_weggezogen() {
    let mut p = Product::new();
    let head = git(&p.root(), &["rev-parse", "HEAD"]);
    let running = p.open();
    let _: i64 = running
        .query_row("SELECT count(*) FROM entries", [], |r| r.get(0))
        .unwrap();
    let proposal = p.look("Schritt 1").proposal;
    let err = p.go("Schritt 1", proposal, false).unwrap_err();
    assert!(err.contains("läuft noch"), "{err}");
    drop(running);
    assert_eq!(git(&p.root(), &["rev-parse", "HEAD"]), head);
    assert_eq!(p.titles(), ["Suppe", "Kuchen"]);
    assert_eq!(p.plan(), "xxx");
}

#[test]
fn scheitert_der_code_bleiben_auch_die_daten() {
    let mut p = Product::new();
    let head = git(&p.root(), &["rev-parse", "HEAD"]);
    let proposal = p.look("Schritt 1").proposal;
    // Ein eigener Hook des Projekts lehnt jeden Commit ab.
    let hook = p.root().join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(p.go("Schritt 1", proposal, false).is_err());
    assert_eq!(git(&p.root(), &["rev-parse", "HEAD"]), head);
    assert_eq!(p.titles(), ["Suppe", "Kuchen"]);
    assert_eq!(p.plan(), "xxx");
    assert!(p.root().join("public/drei.js").exists());
    assert_eq!(p.journey.stage, Stage::Live);
}

#[test]
fn geloeschte_daten_kommen_ohne_aenderung_am_code_zurueck() {
    let mut p = Product::new();
    p.vault.keep(&p.data()).unwrap();
    let head = git(&p.root(), &["rev-parse", "HEAD"]);
    fs::remove_dir_all(p.data()).unwrap();
    let look = p.look("Schritt 3");
    assert_eq!((look.now, look.undone.len()), (None, 0));
    assert!(matches!(look.proposal, DataChoice::Copy { .. }));
    p.go("Schritt 3", look.proposal, false).unwrap();
    assert_eq!(p.titles(), ["Suppe", "Kuchen"]);
    assert_eq!(git(&p.root(), &["rev-parse", "HEAD"]), head);
    assert_eq!(p.journey.stage, Stage::Live);
    assert_eq!(p.journey.status, Status::Idle);
    assert_eq!(p.journey.log[0].kind, LogKind::DataRestored);
}

#[test]
fn ohne_passende_kopie_beginnt_das_produkt_leer_und_nichts_geht_verloren() {
    let mut p = Product::new();
    p.vault = Vault::new(&p.dir.path().join("leer"), &p.root());
    let look = p.look("Schritt 1");
    assert_eq!(look.proposal, DataChoice::Empty);
    assert!(p.go("Schritt 1", DataChoice::Keep, false).is_err());
    p.go("Schritt 1", DataChoice::Empty, false).unwrap();
    assert!(now(&p.data()).is_none());
    p.start();
    let look = p.look("Schritt 3");
    p.go("Schritt 3", look.proposal, false).unwrap();
    assert_eq!(p.titles(), ["Suppe", "Kuchen"]);
}

#[test]
fn unbekannte_staende_werden_abgelehnt() {
    let mut p = Product::new();
    for commit in ["--help", "abc", "0123456789"] {
        let trip = Trip {
            commit: commit.into(),
            data: DataChoice::Keep,
            leave_out: false,
        };
        assert!(travel(&mut p.journey, &trip, &p.vault, day(), 1).is_err());
    }
    assert!(outlook(&p.journey, "--help", &p.vault).is_err());
}

#[test]
fn bilder_vom_spaeteren_stand_verschwinden_mit_ihm() {
    let mut p = Product::new();
    let report = Report {
        commit: p.commit("Schritt 3"),
        ..Report::default()
    };
    p.journey.trial = Some(report.clone());
    // Nur andere Daten: Das Produkt selbst ist noch dasselbe.
    p.go("Schritt 3", DataChoice::Empty, false).unwrap();
    assert_eq!(p.journey.trial, Some(report));
    p.go("Schritt 2", DataChoice::Keep, false).unwrap();
    assert_eq!(p.journey.trial, None);
}

#[test]
fn klickwege_gehen_mit_dem_code_zurueck() {
    let mut p = Product::new();
    let route = |feature: &str| Route {
        feature: feature.into(),
        steps: vec![Step::Expect {
            text: feature.into(),
        }],
    };
    let save = |p: &mut Product, routes: &[Route], label: &str| {
        keep(&p.root(), routes, "de").unwrap();
        git(&p.root(), &["add", KEPT]);
        git(&p.root(), &["commit", "-qm", label]);
        let commit = git(&p.root(), &["rev-parse", "HEAD"]);
        p.journey.savepoint(9, &commit, label);
    };
    save(&mut p, &[route("a")], "Eins");
    save(&mut p, &[route("a"), route("b")], "Zwei");
    p.go("Eins", DataChoice::Keep, false).unwrap();
    assert_eq!(kept(&p.root()).unwrap(), [route("a")]);
    // Damals gab es noch keine.
    p.go("Schritt 2", DataChoice::Keep, false).unwrap();
    assert!(!p.root().join(KEPT).exists());
    p.go("Zwei", DataChoice::Keep, false).unwrap();
    assert_eq!(kept(&p.root()).unwrap().len(), 2);
}
