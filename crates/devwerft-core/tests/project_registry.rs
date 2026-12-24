//! Projektliste: aufnehmen, wählen, umbenennen, entfernen.

use devwerft_core::project::{ProjectRegistry, RegistryError, belongs_to};
use tempfile::TempDir;

fn setup() -> (TempDir, ProjectRegistry) {
    let dir = TempDir::new().unwrap();
    let registry = ProjectRegistry::new(&dir.path().join("config").join("projects.json"));
    (dir, registry)
}

#[test]
fn leere_liste_ohne_datei() {
    let (_dir, reg) = setup();
    let view = reg.view().unwrap();
    assert!(view.projects.is_empty());
    assert_eq!(view.active, None);
}

#[test]
fn aufnehmen_waehlt_und_nutzt_ordnernamen() {
    let (dir, reg) = setup();
    let path = dir.path().join("Mein Shop");
    std::fs::create_dir(&path).unwrap();

    let entry = reg.add(&path, None, 100).unwrap();

    assert_eq!(entry.name, "Mein Shop");
    assert_eq!(entry.id, "mein-shop");
    let view = reg.view().unwrap();
    assert_eq!(view.active.as_deref(), Some("mein-shop"));
    assert_eq!(view.projects.len(), 1);
    assert!(!view.projects[0].missing);
    assert_eq!(view.projects[0].kind, None);
}

#[test]
fn gleicher_ordner_nur_einmal_auch_ueber_umweg() {
    let (dir, reg) = setup();
    let path = dir.path().join("app");
    std::fs::create_dir(&path).unwrap();
    reg.add(&path, None, 1).unwrap();
    let detour = dir.path().join("app").join("..").join("app");

    let again = reg.add(&detour, Some("Neuer Name"), 2).unwrap();

    assert_eq!(again.id, "app");
    assert_eq!(again.name, "Neuer Name");
    assert_eq!(reg.view().unwrap().projects.len(), 1);
}

#[test]
fn gleiche_namen_bekommen_eigene_kennung() {
    let (dir, reg) = setup();
    for sub in ["a/web", "b/web"] {
        std::fs::create_dir_all(dir.path().join(sub)).unwrap();
    }
    let first = reg.add(&dir.path().join("a/web"), None, 1).unwrap();
    let second = reg.add(&dir.path().join("b/web"), None, 2).unwrap();
    assert_eq!(first.id, "web");
    assert_eq!(second.id, "web-2");
}

#[test]
fn umlaute_in_kennung() {
    let (dir, reg) = setup();
    let path = dir.path().join("x");
    std::fs::create_dir(&path).unwrap();
    let entry = reg.add(&path, Some("Größe & Übersicht"), 1).unwrap();
    assert_eq!(entry.id, "groesse-uebersicht");
}

#[test]
fn fehlender_ordner_wird_abgelehnt() {
    let (dir, reg) = setup();
    let err = reg
        .add(&dir.path().join("gibt-es-nicht"), None, 1)
        .unwrap_err();
    assert!(matches!(err, RegistryError::NotADirectory(_)));
}

#[test]
fn zuletzt_gewaehltes_zuerst() {
    let (dir, reg) = setup();
    for name in ["alt", "neu"] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
    }
    reg.add(&dir.path().join("alt"), None, 1).unwrap();
    reg.add(&dir.path().join("neu"), None, 2).unwrap();
    reg.activate("alt", 3).unwrap();

    let view = reg.view().unwrap();
    assert_eq!(view.active.as_deref(), Some("alt"));
    let names: Vec<_> = view.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["alt", "neu"]);
}

#[test]
fn umbenennen_und_leerer_name() {
    let (dir, reg) = setup();
    std::fs::create_dir(dir.path().join("p")).unwrap();
    reg.add(&dir.path().join("p"), None, 1).unwrap();

    reg.rename("p", "  Projekt P ").unwrap();
    assert_eq!(reg.view().unwrap().projects[0].name, "Projekt P");
    assert_eq!(reg.rename("p", " "), Err(RegistryError::EmptyName));
    assert_eq!(reg.rename("x", "y"), Err(RegistryError::UnknownProject));
}

#[test]
fn entfernen_laesst_ordner_stehen_und_waehlt_naechstes() {
    let (dir, reg) = setup();
    for name in ["eins", "zwei", "drei"] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
    }
    reg.add(&dir.path().join("eins"), None, 1).unwrap();
    reg.add(&dir.path().join("zwei"), None, 3).unwrap();
    reg.add(&dir.path().join("drei"), None, 2).unwrap();
    reg.activate("drei", 4).unwrap();

    reg.remove("drei").unwrap();

    assert!(dir.path().join("drei").is_dir());
    let view = reg.view().unwrap();
    assert_eq!(view.projects.len(), 2);
    assert_eq!(view.active.as_deref(), Some("zwei"));
    assert_eq!(reg.remove("drei"), Err(RegistryError::UnknownProject));
}

#[test]
fn verschobener_ordner_wird_markiert() {
    let (dir, reg) = setup();
    let path = dir.path().join("weg");
    std::fs::create_dir(&path).unwrap();
    reg.add(&path, None, 1).unwrap();
    std::fs::remove_dir(&path).unwrap();
    assert!(reg.view().unwrap().projects[0].missing);
}

#[test]
fn projektart_aus_marker() {
    let (dir, reg) = setup();
    let path = dir.path().join("spiel");
    std::fs::create_dir_all(path.join(".devwerft")).unwrap();
    std::fs::write(path.join(".devwerft/project.json"), r#"{"kind":"game"}"#).unwrap();
    reg.add(&path, None, 1).unwrap();
    assert_eq!(
        reg.view().unwrap().projects[0].kind,
        Some(devwerft_core::project::ProjectKind::Game)
    );
}

#[test]
fn beschaedigte_datei_sperrt_die_projektliste_nicht() {
    let (dir, reg) = setup();
    std::fs::create_dir_all(dir.path().join("config")).unwrap();
    std::fs::write(dir.path().join("config/projects.json"), "{kaputt").unwrap();
    assert!(reg.view().unwrap().projects.is_empty());
    let kept = devwerft_core::damaged::list(&[dir.path().join("config")]);
    assert_eq!(std::fs::read_to_string(&kept[0].copy).unwrap(), "{kaputt");
}

#[test]
fn unterordner_gehoert_zum_projekt() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("p");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(dir.path().join("p2")).unwrap();
    assert!(belongs_to(&root, &root));
    assert!(belongs_to(&root, &root.join("src")));
    assert!(!belongs_to(&root, &dir.path().join("p2")));
}
