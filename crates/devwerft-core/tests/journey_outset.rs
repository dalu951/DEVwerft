//! Neue Produkte vom Handy (ADR-0126): Aus einer Idee entsteht genau ein Projekt,
//! egal wie oft das Handy sie schickt.

use std::fs;
use std::path::PathBuf;

use devwerft_core::attachments::{AttachmentStore, set_for_project};
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Begun, Idea, IncomingPhotos, JourneyStore, Outset, PhotoPiece, Stage, Status,
};
use devwerft_core::project::{ProjectEntry, ProjectRegistry};

const JPEG: &[u8] = b"\xff\xd8\xff\xe0 ein Foto";

struct Desk {
    dir: tempfile::TempDir,
    parent: PathBuf,
    projects: ProjectRegistry,
    journeys: JourneyStore,
    attachments: AttachmentStore,
    photos: IncomingPhotos,
}

impl Desk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let parent = root.join("Projekte");
        fs::create_dir(&parent).unwrap();
        Self {
            projects: ProjectRegistry::new(&root.join("projects.json")),
            journeys: JourneyStore::new(&root.join("journeys.json")),
            attachments: AttachmentStore::new(&root.join("anhaenge")),
            photos: IncomingPhotos::default(),
            parent,
            dir,
        }
    }

    fn begin(&self, idea: &Idea) -> Result<Begun, String> {
        self.begin_with(idea, || Ok((HarnessKind::Codex, true)))
    }

    fn begin_with(
        &self,
        idea: &Idea,
        builder: impl FnOnce() -> Result<(HarnessKind, bool), String>,
    ) -> Result<Begun, String> {
        let file = self.dir.path().join("vom-handy.json");
        let outset = Outset {
            file: &file,
            parent: &self.parent,
            projects: &self.projects,
            journeys: &self.journeys,
            attachments: &self.attachments,
        };
        outset.begin(idea, 7, builder)
    }

    fn there(&self, idea: &Idea) -> (ProjectEntry, bool) {
        match self.begin(idea).unwrap() {
            Begun::There { project, fresh } => (project, fresh),
            Begun::Missing(photos) => panic!("{photos:?} fehlen"),
        }
    }

    fn piece(&self, photo: &str, from: usize, total: usize, data: &[u8]) -> Result<(), String> {
        let piece = PhotoPiece {
            key: KEY,
            photo,
            from,
            total,
            data,
        };
        self.photos.add(&self.attachments, piece)
    }

    fn folders(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.parent)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

const KEY: &str = "0123456789abcdef";

fn idea() -> Idea {
    Idea {
        key: KEY.into(),
        name: "Rezepte".into(),
        text: " Ein Rezeptbuch ".into(),
        language: "de".into(),
        photos: vec![],
    }
}

#[test]
fn aus_einer_idee_wird_ein_projekt_das_beim_bild_haelt() {
    let desk = Desk::new();
    let other = tempfile::tempdir().unwrap();
    let open = desk.projects.add(other.path(), None, 1).unwrap();

    let (project, fresh) = desk.there(&idea());
    assert!(fresh);
    assert_eq!(project.name, "Rezepte");
    // Am Rechner bleibt offen, was dort offen war.
    assert_eq!(desk.projects.load().unwrap().active, Some(open.id));

    let journey = desk.journeys.get(&project.path).unwrap().unwrap();
    assert_eq!(journey.idea, "Ein Rezeptbuch");
    assert_eq!((journey.harness, journey.hooks), (HarnessKind::Codex, true));
    assert_eq!(
        (journey.stage, &journey.status),
        (Stage::Picture, &Status::Working)
    );
    assert_eq!(journey.base, "main");
    assert!(!journey.trust, "ohne Bestätigung wird nichts gebaut");
}

#[test]
fn noch_einmal_geschickt_entsteht_kein_zweites() {
    let desk = Desk::new();
    let (first, _) = desk.there(&idea());
    let again = desk
        .begin_with(&idea(), || panic!("fragt nicht mehr nach dem Agenten"))
        .unwrap();
    assert_eq!(
        again,
        Begun::There {
            project: first.clone(),
            fresh: false
        }
    );
    assert_eq!(desk.folders(), ["Rezepte"]);

    // Am Rechner entfernt: Eine späte Wiederholung holt es nicht zurück.
    desk.projects.remove(&first.id).unwrap();
    assert!(desk.begin(&idea()).unwrap_err().contains("nicht mehr"));
    assert_eq!(desk.folders(), ["Rezepte"]);
}

#[test]
fn zwei_gleichzeitige_anfragen_ergeben_ein_projekt() {
    let desk = Desk::new();
    let fresh: Vec<bool> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| desk.there(&idea()).1))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    assert_eq!(fresh.iter().filter(|f| **f).count(), 1);
    assert_eq!(desk.folders(), ["Rezepte"]);
}

#[test]
fn nach_einem_absturz_geht_es_im_selben_ordner_weiter() {
    let desk = Desk::new();
    let (project, _) = desk.there(&idea());
    // Wie abgestürzt, bevor der Weg gespeichert war.
    desk.journeys.remove(&project.path).unwrap();
    let file = desk.dir.path().join("vom-handy.json");
    let mut known: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    known[0]["project"] = serde_json::Value::Null;
    fs::write(&file, known.to_string()).unwrap();

    let (again, fresh) = desk.there(&idea());
    assert_eq!((again.id, fresh), (project.id, true));
    assert_eq!(desk.folders(), ["Rezepte"]);
    assert!(desk.journeys.get(&again.path).unwrap().is_some());
}

#[test]
fn vorhandene_ordner_bleiben_unberuehrt() {
    let desk = Desk::new();
    fs::create_dir(desk.parent.join("Rezepte")).unwrap();
    let (project, _) = desk.there(&idea());
    assert_eq!(project.name, "Rezepte 2");
    assert_eq!(desk.folders(), ["Rezepte", "Rezepte 2"]);
    assert_eq!(
        fs::read_dir(desk.parent.join("Rezepte")).unwrap().count(),
        0
    );
}

#[test]
fn was_nicht_geht_legt_nichts_an() {
    let desk = Desk::new();
    let bad = |change: fn(&mut Idea)| {
        let mut idea = idea();
        change(&mut idea);
        desk.begin(&idea).unwrap_err()
    };
    bad(|i| i.key = "../../etc".into());
    bad(|i| i.key = "kurz".into());
    bad(|i| i.text = "  ".into());
    bad(|i| i.text = "x".repeat(20_001));
    bad(|i| i.name = "../weg".into());
    bad(|i| i.photos = vec!["../../geheim".into()]);
    bad(|i| {
        i.photos = ["aaaaaaaa", "bbbbbbbb", "cccccccc", "dddddddd"]
            .map(String::from)
            .into()
    });
    desk.begin_with(&idea(), || Err("Kein Agent.".into()))
        .unwrap_err();
    assert!(desk.folders().is_empty());

    fs::remove_dir(&desk.parent).unwrap();
    let message = desk.begin(&idea()).unwrap_err();
    assert!(
        !message.contains(&*desk.parent.to_string_lossy()),
        "{message}"
    );
}

#[test]
fn fotos_kommen_in_stuecken_und_gehoeren_dann_zum_produkt() {
    let desk = Desk::new();
    let with = Idea {
        photos: vec!["aaaaaaaa".into(), "bbbbbbbb".into()],
        ..idea()
    };
    assert_eq!(desk.begin(&with), Ok(Begun::Missing(with.photos.clone())));
    assert!(desk.folders().is_empty());

    let total = JPEG.len();
    desk.piece("aaaaaaaa", 0, total, &JPEG[..6]).unwrap();
    desk.piece("aaaaaaaa", 6, total, &JPEG[6..]).unwrap();
    // Dasselbe Foto noch einmal, und eines, das am Ende nicht dabei ist.
    desk.piece("aaaaaaaa", 0, total, JPEG).unwrap();
    desk.piece("cccccccc", 0, total, JPEG).unwrap();
    assert_eq!(
        desk.begin(&with),
        Ok(Begun::Missing(vec!["bbbbbbbb".into()]))
    );
    desk.piece("bbbbbbbb", 0, total, JPEG).unwrap();

    let (project, _) = desk.there(&with);
    let journey = desk.journeys.get(&project.path).unwrap().unwrap();
    assert_eq!(
        journey.idea,
        "Ein Rezeptbuch\n\nAnhang: foto-aaaaaaaa.jpg, foto-bbbbbbbb.jpg"
    );
    let kept = desk
        .attachments
        .list(&set_for_project(&project.path))
        .unwrap();
    assert_eq!(kept.len(), 2);
    assert!(
        desk.attachments
            .list(&format!("handy-{KEY}"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn kaputte_fotos_werden_abgelehnt() {
    let desk = Desk::new();
    let total = JPEG.len();
    // Ein Stück fehlt, danach geht es nur von vorn.
    desk.piece("aaaaaaaa", 0, total, &JPEG[..6]).unwrap();
    desk.piece("aaaaaaaa", 8, total, &JPEG[8..]).unwrap_err();
    desk.piece("aaaaaaaa", 6, total, &JPEG[6..]).unwrap_err();
    // Mehr als angekündigt, zu groß, leer, kein Bild, fremder Name.
    desk.piece("aaaaaaaa", 0, 5, JPEG).unwrap_err();
    desk.piece("aaaaaaaa", 0, 5_000_000, JPEG).unwrap_err();
    desk.piece("aaaaaaaa", 0, 0, b"").unwrap_err();
    desk.piece("aaaaaaaa", 0, 9, b"#!/bin/sh").unwrap_err();
    desk.piece("../../aaaa", 0, total, JPEG).unwrap_err();
    assert!(
        desk.attachments
            .list(&format!("handy-{KEY}"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn angefangene_fotos_fuellen_den_speicher_nicht() {
    let desk = Desk::new();
    let big = 4 * 1024 * 1024;
    let start = [0u8; 1024 * 1024];
    for i in 0..40 {
        desk.piece(&format!("foto{i:04}"), 0, big, &start).unwrap();
    }
    // Das erste musste weichen, ein neuer Versuch geht.
    desk.piece("foto0000", start.len(), big, &start)
        .unwrap_err();
    desk.piece("aaaaaaaa", 0, JPEG.len(), JPEG).unwrap();
}
