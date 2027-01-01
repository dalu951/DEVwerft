//! Übersicht und Aufräumen des Speicherplatzes (ADR-0148).

use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::copies::Copies;
use devwerft_core::git::Repo;
use devwerft_core::space::{Area, Kind, Places, Settings, SpaceStore, Tidied};
use devwerft_core::vault::Vault;
use tempfile::TempDir;

struct World {
    _dir: TempDir,
    root: PathBuf,
    places: Places,
    copies: Copies,
    projects: Vec<(String, PathBuf)>,
}

fn write(dir: &Path, name: &str, bytes: usize) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, vec![b'x'; bytes]).unwrap();
}

fn world() -> World {
    let dir = TempDir::new().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let root = base.join("home/app");
    fs::create_dir_all(&root).unwrap();
    git2::Repository::init(&root).unwrap();
    let repo = Repo::open(&root).unwrap();
    repo.set_identity("Test", "test@example.com").unwrap();
    fs::write(root.join(".gitignore"), "node_modules/\n").unwrap();
    repo.stage(&[".gitignore"]).unwrap();
    repo.commit("docs: Anfang").unwrap();
    // Unter Linux sind beide Datenordner derselbe.
    let data = base.join("data");
    let places = Places {
        local: data.clone(),
        cache: base.join("cache"),
        tools: base.join("werkzeuge"),
        data: data.clone(),
    };
    let copies = Copies::new(
        base.join("config/arbeitskopien.json"),
        base.join("home"),
        data.join("arbeitskopien"),
    );
    World {
        places,
        copies,
        projects: vec![("App".into(), root.clone())],
        root,
        _dir: dir,
    }
}

impl World {
    fn survey(&self, busy: bool) -> Vec<Area> {
        self.places.survey(&self.copies, &self.projects, &|_| busy)
    }
}

fn of(areas: &[Area], kind: Kind) -> Option<&Area> {
    areas.iter().find(|area| area.kind == kind)
}

fn about(bytes: u64, expected: u64) -> bool {
    (expected..expected + 100_000).contains(&bytes)
}

#[test]
fn zaehlt_jeden_bereich_einmal_und_nennt_entbehrliches() {
    let w = world();
    assert!(w.survey(false).is_empty());
    let repo = Repo::open(&w.root).unwrap();
    let made = w.copies.create(&repo, "Suche", "claude", None).unwrap();
    write(&made.copy.worktree.path, "node_modules/a.js", 700_000);
    write(&w.places.local, "lokale-modelle/m.gguf", 900_000);
    write(&w.places.local, "browser/chrome", 500_000);
    write(&w.places.data, "agenten-cache/npm/x", 400_000);
    write(&w.places.data, "agenten-cache/go-bin/werkzeug", 200_000);
    write(&w.places.data, "history/a.json", 300_000);
    write(&w.places.cache, "verlauf.sqlite", 300_000);

    let areas = w.survey(false);
    let bytes = |kind| of(&areas, kind).unwrap().bytes;
    assert!(about(bytes(Kind::Models), 900_000), "{areas:?}");
    assert!(about(bytes(Kind::Copies), 700_000), "{areas:?}");
    assert!(about(bytes(Kind::Browser), 500_000), "{areas:?}");
    assert!(about(bytes(Kind::AgentCache), 400_000), "{areas:?}");
    assert!(about(bytes(Kind::History), 600_000), "{areas:?}");
    // Nichts davon steht noch einmal unter „Übriges“, selbst Installiertes schon.
    assert!(about(bytes(Kind::Other), 200_000), "{areas:?}");
    assert!(of(&areas, Kind::Tools).is_none());
    assert!(areas.is_sorted_by(|a, b| a.bytes >= b.bytes));

    let copies = of(&areas, Kind::Copies).unwrap();
    assert!(copies.spare >= 700_000 && copies.parts[0].name == "App");
    assert_eq!(of(&areas, Kind::Models).unwrap().spare, 0);
    assert_eq!(of(&w.survey(true), Kind::Copies).unwrap().spare, 0);

    w.places.drop_browser().unwrap();
    w.places.drop_caches().unwrap();
    let areas = w.survey(false);
    assert!(of(&areas, Kind::Browser).is_none() && of(&areas, Kind::AgentCache).is_none());
    assert!(w.places.data.join("agenten-cache/go-bin/werkzeug").exists());
    assert!(w.places.data.join("lokale-modelle/m.gguf").exists());
}

#[test]
fn produktdaten_auch_von_projekten_die_nicht_mehr_dastehen() {
    let w = world();
    let folder = w.places.data.join("produktdaten");
    for (n, project) in [w.root.clone(), w.root.with_file_name("weg")]
        .iter()
        .enumerate()
    {
        let data = project.join("data");
        for i in 0..5 {
            write(&data, "liste.txt", 100_000 + n * 10 + i);
            Vault::new(&folder, project).keep(&data).unwrap().unwrap();
        }
    }
    let areas = w.survey(false);
    let found = of(&areas, Kind::ProductData).unwrap();
    assert!(found.bytes >= 1_000_000, "{found:?}");
    assert_eq!(found.parts.len(), 1);
    assert!(about(found.spare, 200_000), "{found:?}");
    w.places
        .thin_product_data(std::slice::from_ref(&w.root))
        .unwrap();
    assert_eq!(Vault::new(&folder, &w.root).list().len(), 3);
    let gone = Vault::new(&folder, &w.root.with_file_name("weg"));
    assert_eq!(gone.list().len(), 5);
}

#[test]
fn kopien_vom_eigenen_server_zaehlen_zum_selben_produkt() {
    let w = world();
    let folder = w.places.data.join("produktdaten");
    let data = w.root.join("data");
    write(&data, "liste.txt", 100_000);
    Vault::new(&folder, &w.root).keep(&data).unwrap().unwrap();
    let server = Vault::of_server(&folder, &w.root);
    for i in 0..5 {
        write(&data, "liste.txt", 200_000 + i);
        server.take_in(&data, 1_000 + i as i64).unwrap().unwrap();
    }
    let areas = w.survey(false);
    let found = of(&areas, Kind::ProductData).unwrap();
    assert_eq!(found.parts.len(), 1);
    assert!(about(found.parts[0].bytes, 1_100_000), "{found:?}");
    assert!(about(found.spare, 400_000), "{found:?}");
    w.places
        .thin_product_data(std::slice::from_ref(&w.root))
        .unwrap();
    assert_eq!(server.list().len(), 3);
    assert_eq!(Vault::new(&folder, &w.root).list().len(), 1);
}

#[cfg(unix)]
#[test]
fn verweise_zaehlen_nicht_und_bleiben_beim_loeschen_heil() {
    let w = world();
    let strange = w.root.with_file_name("fremd");
    write(&strange, "brief.txt", 900_000);
    fs::create_dir_all(w.places.data.join("agenten-cache")).unwrap();
    for name in ["browser", "agenten-cache/npm"] {
        std::os::unix::fs::symlink(&strange, w.places.data.join(name)).unwrap();
    }
    let total: u64 = w.survey(false).iter().map(|area| area.bytes).sum();
    assert!(total < 100_000, "{total}");
    w.places.drop_browser().unwrap();
    w.places.drop_caches().unwrap();
    assert!(strange.join("brief.txt").exists());
}

#[cfg(unix)]
#[test]
fn verweise_als_zwischenordner_im_cache_bleiben_heil() {
    let w = world();
    let strange = w.root.with_file_name("fremd");
    write(&strange, "npm/brief.txt", 900_000);
    write(&strange, "registry/paket.crate", 900_000);

    // 1. agenten-cache selbst ist ein Verweis.
    fs::create_dir_all(&w.places.data).unwrap();
    std::os::unix::fs::symlink(&strange, w.places.data.join("agenten-cache")).unwrap();
    let total: u64 = w.survey(false).iter().map(|area| area.bytes).sum();
    assert!(total < 100_000, "{total}");
    w.places.drop_caches().unwrap();
    assert!(strange.join("npm/brief.txt").exists());

    // 2. agenten-cache ist echt, agenten-cache/cargo ist ein Verweis.
    fs::remove_file(w.places.data.join("agenten-cache")).unwrap();
    fs::create_dir_all(w.places.data.join("agenten-cache")).unwrap();
    std::os::unix::fs::symlink(&strange, w.places.data.join("agenten-cache/cargo")).unwrap();
    let total: u64 = w.survey(false).iter().map(|area| area.bytes).sum();
    assert!(total < 100_000, "{total}");
    w.places.drop_caches().unwrap();
    assert!(strange.join("registry/paket.crate").exists());
}

#[test]
fn einstellung_ist_an_und_nach_schaden_wird_nichts_geloescht() {
    let dir = TempDir::new().unwrap();
    let store = SpaceStore::new(dir.path().join("speicherplatz.json"));
    assert_eq!(store.load(), Settings::default());
    let last = Some(Tidied { at: 7, freed: 9 });
    store.change(|s| s.last = last).unwrap();
    store.change(|s| s.auto = false).unwrap();
    assert_eq!(store.load(), Settings { auto: false, last });
    // Ein Ordner an dieser Stelle lässt sich nicht lesen.
    let blocked = SpaceStore::new(dir.path());
    assert!(!blocked.load().auto);
}
