//! Wer sich einen Projektordner teilen darf (ADR-0098).

use devwerft_core::git::Repo;
use devwerft_core::harness::Autonomy;
use devwerft_core::project::{Occupancy, Occupant, Use};
use tempfile::{TempDir, tempdir};

fn project() -> TempDir {
    let dir = tempdir().unwrap();
    Repo::init(dir.path()).unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    dir
}

#[test]
fn wer_branches_wechselt_arbeitet_allein() {
    let dir = project();
    let at = |usage| Occupancy::new(dir.path(), usage, Occupant::Session);
    let fits = |a, b| at(a).obstacle([&at(b)]).is_none();

    for busy in [Use::Alone, Use::Writes] {
        assert!(!fits(Use::Alone, busy));
        assert!(!fits(busy, Use::Alone));
    }
    // Zwei freie Sitzungen und Lesen gehen weiterhin nebeneinander.
    assert!(fits(Use::Writes, Use::Writes));
    for busy in [Use::Alone, Use::Writes, Use::Reads] {
        assert!(fits(Use::Reads, busy));
        assert!(fits(busy, Use::Reads));
    }
    assert!(at(Use::Alone).obstacle([]).is_none());
}

#[test]
fn ein_unterordner_gehoert_zum_projekt_ein_anderes_nicht() {
    let (dir, other) = (project(), project());
    let product = Occupancy::new(dir.path(), Use::Alone, Occupant::Product);

    let below = Occupancy::new(&dir.path().join("src"), Use::Writes, Occupant::Session);
    assert!(below.obstacle([&product]).unwrap().contains("Mein Produkt"));
    assert!(product.obstacle([&below]).unwrap().contains("ein Agent"));

    let elsewhere = Occupancy::new(other.path(), Use::Alone, Occupant::Flow);
    assert!(elsewhere.obstacle([&product]).is_none());

    // Ohne Git zählt der Ordner selbst.
    let plain = tempdir().unwrap();
    let flow = Occupancy::new(plain.path(), Use::Alone, Occupant::Flow);
    let repair = Occupancy::new(plain.path(), Use::Alone, Occupant::Repair);
    assert!(repair.obstacle([&flow]).unwrap().contains("Feature bauen"));
    assert!(flow.obstacle([&repair]).unwrap().contains("CI"));
    let merge = Occupancy::new(plain.path(), Use::Writes, Occupant::Handover);
    assert!(flow.obstacle([&merge]).unwrap().contains("eingespielt"));
}

#[test]
fn eine_arbeitskopie_stoert_das_projekt_nicht() {
    let (dir, copies) = (project(), tempdir().unwrap());
    let repo = Repo::open(dir.path()).unwrap();
    repo.set_identity("Test", "test@example.org").unwrap();
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    repo.stage(&["a.txt"]).unwrap();
    repo.commit("feat: a").unwrap();
    let copy = repo.add_worktree(copies.path(), "Suche", "claude").unwrap();

    let product = Occupancy::new(dir.path(), Use::Alone, Occupant::Product);
    let agent = Occupancy::new(&copy.path, Use::Writes, Occupant::Session);
    assert!(product.obstacle([&agent]).is_none());
}

#[test]
fn nur_lesende_sitzungen_belegen_nichts() {
    assert_eq!(Use::of_session(Autonomy::ReadOnly), Use::Reads);
    assert_eq!(Use::of_session(Autonomy::Careful), Use::Writes);
    assert_eq!(Use::of_session(Autonomy::Autonomous), Use::Writes);
}
