//! Beschädigte Zustandsdateien sperren keinen Bereich und gehen nie verloren.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::damaged::{self, FOLDER};

type Notes = BTreeMap<String, u32>;

fn setup(content: &[u8]) -> (tempfile::TempDir, PathBuf, [PathBuf; 1]) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notizen.json");
    fs::write(&file, content).unwrap();
    let dirs = [dir.path().to_path_buf()];
    (dir, file, dirs)
}

#[test]
fn lesbares_und_fehlendes_wird_nicht_gemeldet() {
    let (dir, file, dirs) = setup(br#"{"a":1}"#);
    assert_eq!(damaged::read::<Notes>(&file).unwrap()["a"], 1);
    let missing = dir.path().join("fehlt.json");
    assert!(damaged::read::<Notes>(&missing).unwrap().is_empty());
    assert!(damaged::list(&dirs).is_empty());
    assert!(!dir.path().join(FOLDER).exists());
}

#[test]
fn der_alte_inhalt_liegt_beiseite_und_der_bereich_oeffnet_sich() {
    // Abgeschnitten, leer nach einem Stromausfall, kein Text, falscher Aufbau.
    for content in [&br#"{"a":1"#[..], b"", b"\xff\xfe\0", br#"{"a":"x"}"#] {
        let (dir, file, dirs) = setup(content);
        assert!(damaged::read::<Notes>(&file).unwrap().is_empty());
        // Mehrfaches Lesen meldet dasselbe nur einmal.
        assert!(damaged::read::<Notes>(&file).unwrap().is_empty());
        let found = damaged::list(&dirs);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "notizen.json");
        assert!(found[0].at > 1_700_000_000);
        assert!(!found[0].halts);
        assert_eq!(fs::read(&found[0].copy).unwrap(), content);
        assert!(found[0].copy.starts_with(dir.path().join(FOLDER)));
    }
}

#[test]
fn bestaetigtes_bleibt_liegen_und_meldet_sich_nicht_mehr() {
    let (dir, file, dirs) = setup(b"{kaputt");
    damaged::read::<Notes>(&file).unwrap();
    // Aus zwei gleichen Ordnern kommt jede Meldung nur einmal.
    let twice = [dirs[0].clone(), dirs[0].clone()];
    let found = damaged::list(&twice);
    assert_eq!(found.len(), 1);

    // Fremde Pfade ändern nichts.
    damaged::confirm(&dirs, std::slice::from_ref(&file)).unwrap();
    assert_eq!(damaged::list(&dirs).len(), 1);

    damaged::confirm(&dirs, &[found[0].copy.clone()]).unwrap();
    assert!(damaged::list(&dirs).is_empty());
    let kept = dir.path().join(FOLDER).join("gesehen");
    let kept = kept.join(found[0].copy.file_name().unwrap());
    assert_eq!(fs::read_to_string(kept).unwrap(), "{kaputt");
    // Die Datei selbst ist noch dieselbe, also auch kein neuer Hinweis.
    damaged::read::<Notes>(&file).unwrap();
    assert!(damaged::list(&dirs).is_empty());
}

#[test]
fn ein_neuer_schaden_meldet_sich_wieder() {
    let (_dir, file, dirs) = setup(b"");
    damaged::read::<Notes>(&file).unwrap();
    damaged::confirm(&dirs, &[damaged::list(&dirs)[0].copy.clone()]).unwrap();
    fs::write(&file, "").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let handle = fs::File::options().write(true).open(&file).unwrap();
    handle.set_modified(later).unwrap();
    damaged::read::<Notes>(&file).unwrap();
    assert_eq!(damaged::list(&dirs).len(), 1);
}

#[test]
fn ohne_platz_fuer_die_kopie_bleibt_der_bereich_zu() {
    let (dir, file, _) = setup(b"{kaputt");
    // Statt des Ordners liegt dort eine Datei.
    fs::write(dir.path().join(FOLDER), "").unwrap();
    assert!(damaged::read::<Notes>(&file).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{kaputt");
}

#[test]
fn ein_ordner_statt_einer_datei_ist_ein_fehler() {
    let dir = tempfile::tempdir().unwrap();
    assert!(damaged::read::<Notes>(Path::new(dir.path())).is_err());
}

#[test]
fn gleichzeitiges_lesen_hebt_nur_eine_kopie_auf() {
    let (_dir, file, dirs) = setup(b"{kaputt");
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| damaged::read::<Notes>(&file).unwrap());
        }
    });
    assert_eq!(damaged::list(&dirs).len(), 1);
}

#[test]
fn findet_auch_was_neben_git_liegt() {
    let dir = tempfile::tempdir().unwrap();
    assert!(damaged::in_project(dir.path()).is_empty());
    git2::Repository::init(dir.path()).unwrap();
    let git = dir.path().join(".git");
    let files = [
        git.join("devwerft/reviews.json"),
        git.join("worktrees/kopie/devwerft/review-notes.json"),
    ];
    for file in &files {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "{kaputt").unwrap();
        damaged::read::<Notes>(file).unwrap();
    }
    let mut names: Vec<_> = damaged::list(&damaged::in_project(dir.path()))
        .into_iter()
        .map(|d| d.name)
        .collect();
    names.sort();
    assert_eq!(names, ["review-notes.json", "reviews.json"]);
}
