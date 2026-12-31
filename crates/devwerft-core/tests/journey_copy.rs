//! Produkte kopieren (ADR-0145): Die Kopie steht auf eigenen Füßen, das
//! Original bleibt, wie es ist, und ein Fehler hinterlässt nichts.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::attachments::{AttachmentStore, set_for_project};
use devwerft_core::git::Repo;
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Copying, Feature, Journey, JourneyStore, LogKind, Mark, NewJourney, ProductPicture, Stage,
    Status, TasteStore, Thrift, prepare, remember,
};
use devwerft_core::project::{Block, ProjectRegistry, add_block};
use devwerft_core::publish::{Publication, PublishStore, Target};
use devwerft_core::roadmap::store as plan_store;
use devwerft_core::takeover::{Source, bring, taken};
use devwerft_core::trial::{Route, Step, keep, kept};
use devwerft_core::vault::Vault;

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Desk {
    dir: tempfile::TempDir,
    source: PathBuf,
    projects: ProjectRegistry,
    journeys: JourneyStore,
    attachments: AttachmentStore,
    publications: PublishStore,
}

impl Desk {
    /// Eine fertige Vereinsliste mit Datenbank, Einträgen und Geheimnissen.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let folder = root.join("Projekte/Vereinsliste");
        fs::create_dir_all(&folder).unwrap();
        let projects = ProjectRegistry::new(&root.join("projects.json"));
        let source = projects.add(&folder, None, 1).unwrap().path;
        let desk = Self {
            journeys: JourneyStore::new(&root.join("journeys.json")),
            attachments: AttachmentStore::new(&root.join("anhaenge")),
            publications: PublishStore::new(&root.join("publications.json")),
            projects,
            source,
            dir,
        };
        desk.fill();
        desk
    }

    fn fill(&self) {
        let root = &self.source;
        fs::write(root.join("AGENTS.md"), "# AGENTS.md\n").unwrap();
        add_block(root, "Vereinsliste", Block::Login).unwrap();
        fs::write(
            root.join(".gitignore"),
            "data/\n.env\nwichtig.txt\nnode_modules/\n",
        )
        .unwrap();
        fs::create_dir(root.join("data")).unwrap();
        fs::write(root.join("data/app.sqlite"), "Einträge").unwrap();
        fs::write(root.join(".env"), "MAPS_KEY=geheim").unwrap();
        fs::write(root.join("wichtig.txt"), "ignoriert und doch in Git").unwrap();
        fs::write(root.join(".devwerft/roadmap.json"), "{}").unwrap();
        let base = prepare(root).unwrap();
        git(root, &["add", "--force", "wichtig.txt"]);
        git(root, &["commit", "--quiet", "-m", "mehr"]);
        let new = NewJourney {
            project: root.clone(),
            name: "Vereinsliste".into(),
            idea: "Eine Liste für den Sportverein\n\nAnhang: skizze.png".into(),
            harness: HarnessKind::Codex,
            language: "de".into(),
            trust: false,
            hooks: true,
            helper: Some(HarnessKind::Claude),
        };
        let mut journey = Journey::new(new, &base, 5);
        journey.thrift = Thrift::Balanced;
        journey.picture = Some(ProductPicture {
            title: "Unsere Mitglieder".into(),
            summary: "Alle Mitglieder auf einen Blick.".into(),
            features: vec![Feature {
                title: "Mitglied eintragen".into(),
                detail: String::new(),
            }],
            ..Default::default()
        });
        journey.savepoint(6, &git(root, &["rev-parse", "HEAD"]), "Mitglied eintragen");
        journey.note(6, LogKind::TaskDone, "Mitglied eintragen");
        journey.stage = Stage::Live;
        journey.status = Status::Idle;
        journey.released = true;
        journey.last_care = 6;
        self.journeys.put(&journey).unwrap();
        let set = set_for_project(root);
        for name in ["skizze.png", "spaeter.png"] {
            self.attachments
                .add_bytes(&set, name, b"\x89PNG\r\n\x1a\n")
                .unwrap();
        }
    }

    fn copy(&self, name: &str, wish: &str) -> Result<PathBuf, String> {
        self.copy_of(&self.source, name, wish)
    }

    fn copy_of(&self, source: &Path, name: &str, wish: &str) -> Result<PathBuf, String> {
        let vaults = self.vaults();
        let copying = Copying {
            projects: &self.projects,
            journeys: &self.journeys,
            attachments: &self.attachments,
            publications: &self.publications,
            vaults: &vaults,
        };
        copying
            .make(source, name, wish, 100)
            .map(|project| project.path)
            .map_err(|e| e.to_string())
    }

    fn vaults(&self) -> PathBuf {
        self.dir.path().join("produktdaten")
    }

    fn folders(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.source.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn change(&self, work: impl FnOnce(&mut Journey)) {
        self.journeys.update(&self.source, work).unwrap();
    }
}

/// Alle Dateien samt Inhalt, ohne das Innere von Git.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_name() == ".git" {
                continue;
            }
            if path.is_dir() {
                open.push(path);
            } else {
                found.insert(path.clone(), fs::read(path).unwrap());
            }
        }
    }
    found
}

#[test]
fn die_kopie_hat_eigenen_namen_ordner_und_verlauf() {
    let desk = Desk::new();
    let path = desk.copy(" Chorliste ", "").unwrap();
    assert_eq!(path, desk.source.parent().unwrap().join("Chorliste"));

    let j = desk.journeys.get(&path).unwrap().unwrap();
    assert_eq!(
        (j.name.as_str(), j.harness),
        ("Chorliste", HarnessKind::Codex)
    );
    assert_eq!(j.helper, Some(HarnessKind::Claude));
    assert_eq!(j.thrift, Thrift::Balanced);
    assert_eq!(j.picture.as_ref().unwrap().title, "Chorliste");
    assert_eq!(j.picture.unwrap().features[0].title, "Mitglied eintragen");
    // Sie wird einmal geprüft und ist dann fertig, ohne neu gebaut zu werden.
    assert_eq!((j.stage, j.status), (Stage::Check, Status::Working));
    assert!(j.released && j.polished);
    assert!(j.wishes.is_empty() && j.tally.is_none());
    assert_eq!(j.log.len(), 1);
    assert_eq!(j.log[0].kind, LogKind::Copied);
    assert_eq!(j.log[0].detail, "Vereinsliste");
    assert!(j.idea.contains("Kopie von „Vereinsliste“"), "{}", j.idea);

    assert_eq!(git(&path, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(git(&path, &["status", "--porcelain"]), "");
    assert_eq!(git(&path, &["remote"]), "");
    assert_eq!(j.savepoints.len(), 1);
    assert_eq!(j.savepoints[0].commit, git(&path, &["rev-parse", "HEAD"]));
    assert_eq!(git(&path, &["branch", "--show-current"]), j.base);

    let list = desk.projects.load().unwrap();
    let active = list
        .projects
        .iter()
        .find(|p| Some(&p.id) == list.active.as_ref());
    assert_eq!(active.unwrap().name, "Chorliste");
    assert_eq!(desk.folders(), ["Chorliste", "Vereinsliste"]);
}

#[test]
fn eintraege_schluessel_und_plan_bleiben_beim_original() {
    let desk = Desk::new();
    let root = &desk.source;
    // Versehentlich eingecheckt zählt trotzdem nicht zum Produkt.
    fs::write(root.join(".env.local"), "MAPS_KEY=x").unwrap();
    fs::write(root.join(".env.example"), "MAPS_KEY=\n").unwrap();
    fs::write(root.join("alt.db"), b"SQLite format 3\0Mitglieder").unwrap();
    fs::create_dir(root.join(".netlify")).unwrap();
    fs::write(root.join(".netlify/state.json"), "{}").unwrap();
    git(
        root,
        &[
            "add",
            "--force",
            "data",
            ".env.local",
            ".env.example",
            "alt.db",
            ".netlify",
        ],
    );
    git(root, &["commit", "--quiet", "-m", "zu viel"]);

    let path = desk.copy("Chorliste", "").unwrap();
    for gone in ["data", ".env", ".env.local", "alt.db", ".netlify"] {
        assert!(!path.join(gone).exists(), "{gone}");
    }
    assert!(plan_store::load(&path).unwrap().is_none());
    for there in [
        ".env.example",
        "wichtig.txt",
        "server/main.js",
        ".devwerft/project.json",
    ] {
        assert!(path.join(there).is_file(), "{there}");
        git(&path, &["ls-files", "--error-unmatch", there]);
    }
    assert!(desk.publications.get(&path).unwrap().is_none());
    // Nur was zur Idee gehört, nicht die Anhänge späterer Wünsche.
    let files = desk.attachments.list(&set_for_project(&path)).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["skizze.png"]);
}

#[test]
fn der_neue_name_steht_auch_im_produkt() {
    let desk = Desk::new();
    let route = Route {
        feature: "Mitglied eintragen".into(),
        steps: vec![
            Step::Click {
                on: "Vereinsliste".into(),
            },
            Step::Expect {
                text: "Vereinsliste drucken".into(),
            },
        ],
    };
    keep(&desk.source, &[route], "de").unwrap();
    git(&desk.source, &["add", "."]);
    git(&desk.source, &["commit", "--quiet", "-m", "Klickwege"]);
    let path = desk.copy("Chor & Co", "").unwrap();
    // Git holt die Dateien unter Windows mit CRLF.
    let read = |file: &str| {
        let text = fs::read_to_string(path.join(file)).unwrap();
        text.replace("\r\n", "\n")
    };
    let page = read("public/index.html");
    assert!(page.contains("<title>Chor &amp; Co</title>"), "{page}");
    assert!(page.contains("<h1>Chor &amp; Co</h1>"));
    assert!(read("README.md").starts_with("# Chor & Co"));
    assert!(read("package.json").contains(r#""name": "chor-co""#));
    let steps = &kept(&path).unwrap()[0].steps;
    assert_eq!(
        steps[0],
        Step::Click {
            on: "Chor & Co".into()
        }
    );
    assert!(matches!(&steps[1], Step::Expect { text } if text == "Vereinsliste drucken"));
    // Sonst ersetzte die Kopie auf demselben Server das Original.
    assert!(read("compose.yaml").contains("\nname: chor-co\n"));
}

#[test]
fn original_und_kopie_beruehren_sich_nicht() {
    let desk = Desk::new();
    fs::write(desk.source.join("offen.txt"), "noch nicht gesichert").unwrap();
    let before = snapshot(&desk.source);
    let head = git(&desk.source, &["rev-parse", "HEAD"]);
    let journey = desk.journeys.get(&desk.source).unwrap();

    let path = desk.copy("Chorliste", "").unwrap();
    assert!(!path.join("offen.txt").exists(), "nur Gesichertes");
    fs::write(path.join("README.md"), "ganz anders").unwrap();
    git(&path, &["commit", "--quiet", "-am", "anders"]);
    desk.journeys
        .update(&path, |j| j.inbox.push("Noten".into()))
        .unwrap();

    assert_eq!(snapshot(&desk.source), before);
    assert_eq!(git(&desk.source, &["rev-parse", "HEAD"]), head);
    assert_eq!(desk.journeys.get(&desk.source).unwrap(), journey);
    let set = set_for_project(&desk.source);
    assert_eq!(desk.attachments.list(&set).unwrap().len(), 2);
}

#[test]
fn was_anders_sein_soll_wird_der_erste_wunsch() {
    let desk = Desk::new();
    let path = desk
        .copy("Chorliste", " Mit Stimmlage statt Sportart ")
        .unwrap();
    let j = desk.journeys.get(&path).unwrap().unwrap();
    assert_eq!(j.wishes, ["Mit Stimmlage statt Sportart"]);
}

#[test]
fn die_kopie_einer_kopie_kennt_nur_ihre_letzte_herkunft() {
    let mut desk = Desk::new();
    desk.source = desk.copy("Chorliste", "").unwrap();
    desk.change(|j| {
        j.stage = Stage::Live;
        j.status = Status::Idle;
        j.language = "en".into();
    });
    let path = desk.copy("Orchester", "").unwrap();
    let j = desk.journeys.get(&path).unwrap().unwrap();
    assert!(
        j.idea
            .starts_with("Eine Liste für den Sportverein\n\nAnhang: skizze.png\n\n")
    );
    assert!(j.idea.contains("a copy of “Chorliste”"), "{}", j.idea);
    assert!(!j.idea.contains("Kopie von"), "{}", j.idea);
    assert_eq!(j.savepoints[0].label, "Copy of “Chorliste”");
    let page = fs::read_to_string(path.join("public/index.html")).unwrap();
    assert!(page.contains("<title>Orchester</title>"));
}

#[test]
fn benannte_staende_bleiben_beim_original() {
    let desk = Desk::new();
    let vault = Vault::new(&desk.vaults(), &desk.source);
    let journey = desk.journeys.get(&desk.source).unwrap().unwrap();
    let mark = Mark {
        commit: journey.savepoints[0].commit.clone(),
        name: "Sommerfest".into(),
        starred: true,
    };
    remember(&desk.journeys, &desk.source, &mark, &vault).unwrap();
    let path = desk.copy("Chorliste", "").unwrap();
    let copy = desk.journeys.get(&path).unwrap().unwrap();
    assert!(
        copy.savepoints
            .iter()
            .all(|s| !s.starred && s.copy.is_none())
    );
    assert!(Vault::new(&desk.vaults(), &path).list().is_empty());
}

#[test]
fn ein_fehler_hinterlaesst_nichts() {
    let desk = Desk::new();
    let refused = |name: &str| {
        let before = desk.projects.load().unwrap();
        let err = desk.copy(name, "").unwrap_err();
        assert_eq!(desk.folders(), ["Vereinsliste"], "{name}");
        assert_eq!(desk.projects.load().unwrap(), before);
        assert_eq!(desk.journeys.list().unwrap().len(), 1);
        err
    };
    refused("");
    refused("a/b");
    assert!(refused("Vereinsliste").contains("schon einen Ordner"));

    // Zugangsdaten im Code fallen erst mitten im Kopieren auf.
    let key = format!("const key = \"{}{}\";\n", "AKIA", "Z7Q2M4N8P1R5T9V3");
    fs::write(desk.source.join("server/maps.js"), key).unwrap();
    git(&desk.source, &["add", "server/maps.js"]);
    git(&desk.source, &["commit", "--quiet", "-m", "oh"]);
    assert!(refused("Chorliste").contains("server/maps.js"));
    git(&desk.source, &["reset", "--quiet", "--hard", "HEAD~1"]);

    // Lässt sich der Weg nicht speichern, verschwindet auch der fertige Ordner.
    let file = desk.dir.path().join("journeys.json");
    let journeys = fs::read(&file).unwrap();
    let blocked = JourneyStore::new(&desk.dir.path().join("projects.json/journeys.json"));
    let vaults = desk.vaults();
    let copying = Copying {
        projects: &desk.projects,
        journeys: &blocked,
        attachments: &desk.attachments,
        publications: &desk.publications,
        vaults: &vaults,
    };
    let journey = desk.journeys.get(&desk.source).unwrap().unwrap();
    let before = desk.projects.load().unwrap();
    assert!(copying.make_from(&journey, "Chorliste", "", 9).is_err());
    assert_eq!(desk.folders(), ["Vereinsliste"]);
    assert_eq!(desk.projects.load().unwrap(), before);
    assert_eq!(fs::read(&file).unwrap(), journeys);
}

#[test]
fn nur_ein_fertiges_ruhendes_produkt() {
    let desk = Desk::new();
    for work in [
        (|j: &mut Journey| j.status = Status::Working) as fn(&mut Journey),
        |j| {
            j.status = Status::Idle;
            j.stage = Stage::Build;
        },
        |j| {
            j.stage = Stage::Live;
            j.inbox.push("Suche".into());
        },
    ] {
        desk.change(work);
        assert!(desk.copy("Chorliste", "").unwrap_err().contains("fertig"));
    }
    desk.change(|j| j.inbox.clear());
    desk.copy("Chorliste", "").unwrap();
}

#[test]
fn ein_frueheres_produkt_gleichen_namens_vererbt_nichts() {
    let desk = Desk::new();
    let place = desk.source.parent().unwrap().join("Chorliste");
    let target = Target::Netlify {
        name: "alt".into(),
        site_id: None,
    };
    desk.publications
        .put(&Publication::new(&place, target))
        .unwrap();
    let err = desk.copy("Chorliste", "").unwrap_err();
    assert!(err.contains("gab es hier schon ein Produkt"), "{err}");
    assert_eq!(desk.folders(), ["Vereinsliste"]);
    desk.publications.remove(&place).unwrap();

    let data = desk.dir.path().join("daten");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("app.sqlite"), "alt").unwrap();
    Vault::new(&desk.vaults(), &place).keep(&data).unwrap();
    assert!(desk.copy("Chorliste", "").is_err());
}

#[test]
fn eingebundene_repositories_gehen_nicht_unbemerkt_verloren() {
    let desk = Desk::new();
    let root = &desk.source;
    let head = git(root, &["rev-parse", "HEAD"]);
    git(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{head},teil"),
        ],
    );
    git(root, &["commit", "--quiet", "-m", "teil"]);
    let err = desk.copy("Chorliste", "").unwrap_err();
    assert!(err.contains("andere Repositories"), "{err}");
    assert_eq!(desk.folders(), ["Vereinsliste"]);
}

#[test]
fn auch_neben_einem_fremden_repository() {
    // Liegen alle Projekte in einem Ordner, der selbst ein Repository ist,
    // gehört die Kopie trotzdem sich selbst.
    let desk = Desk::new();
    git(desk.source.parent().unwrap(), &["init", "--quiet"]);
    let path = desk.copy("Chorliste", "").unwrap();
    let top = Repo::open(&path).unwrap().info().unwrap().root;
    assert_eq!(top.canonicalize().unwrap(), path.canonicalize().unwrap());
}

#[test]
fn die_kopie_eines_uebernommenen_produkts_bleibt_uebernommen() {
    let desk = Desk::new();
    let begun = desk.dir.path().join("Angefangen");
    fs::create_dir(&begun).unwrap();
    fs::write(
        begun.join("package.json"),
        r#"{"name":"verein","devDependencies":{"lovable-tagger":"^1.0.0"}}"#,
    )
    .unwrap();
    let parent = desk.source.parent().unwrap();
    let root = bring(&Source::Folder { path: begun }, parent, "Verein", None).unwrap();
    let found = taken(&root).unwrap();
    let mut journey = desk.journeys.get(&desk.source).unwrap().unwrap();
    journey.project = root.clone();
    journey.name = "Verein".into();
    journey.base = git(&root, &["branch", "--show-current"]);
    journey.taken = Some(found.clone());
    desk.journeys.put(&journey).unwrap();

    let path = desk.copy_of(&root, "Chorliste", "").unwrap();
    // Sonst legte der Probelauf bei fremden Diensten Einträge an.
    assert_eq!(taken(&path).unwrap().builder, found.builder);
    let copy = desk.journeys.get(&path).unwrap().unwrap();
    assert!(copy.taken.is_some() && !copy.arriving());
    // Neue Einstellungen der Kopie geraten nicht in Git.
    fs::write(path.join(".env"), "A=b").unwrap();
    assert_eq!(git(&path, &["status", "--porcelain"]), "");

    let own = desk.copy("Turnliste", "").unwrap();
    assert!(taken(&own).is_none());
}

#[test]
fn die_kopie_behaelt_vorlieben_und_zaehlt_nicht_als_zweiter_wunsch() {
    let desk = Desk::new();
    let store = TasteStore::new(&desk.dir.path().join("vorlieben.json"));
    store.add("Alles auf Deutsch").unwrap();
    let mut original = desk.journeys.get(&desk.source).unwrap().unwrap();
    original.idea = "Eine Liste mit großer Schrift".into();
    original.taste = store.list().unwrap();
    desk.journeys.put(&original).unwrap();

    let path = desk.copy("Chorliste", "").unwrap();
    let mut copy = desk.journeys.get(&path).unwrap().unwrap();
    assert_eq!(copy.taste, original.taste);
    let asks = |copy: &Journey| {
        let all = [original.clone(), copy.clone()];
        store.suggestion(&all, None).unwrap().is_some()
    };
    assert!(!asks(&copy), "Der Wunsch ist nur geerbt");
    // Was in der Kopie dazukommt, zählt.
    copy.wishes.push("Große Schrift, bitte".into());
    assert!(asks(&copy));
}
