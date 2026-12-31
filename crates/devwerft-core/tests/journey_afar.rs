//! „Mein Produkt“ am Handy (ADR-0078).

use std::fs;
use std::path::Path;

use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Journey, LogKind, Need, NewJourney, Stage, Status, StuckTask, WaitReason, parse_picture,
    picture_piece,
};
use devwerft_core::trial::Report;

const PICTURE: &str = r#"{"title":"Rezeptbuch","summary":"Sammelt Rezepte.",
 "features":[{"title":"Anlegen"},{"title":"Suchen"},{"title":"Drucken"}],
 "later":["Einkaufsliste"],
 "questions":[{"question":"Nur für dich?","options":["Ja","Nein"],"recommended":0}]}"#;

fn journey(project: &Path) -> Journey {
    let new = NewJourney {
        project: project.to_path_buf(),
        name: "Rezeptbuch".into(),
        idea: "geheime Idee".into(),
        harness: HarnessKind::Claude,
        language: "de".into(),
        trust: false,
        hooks: false,
        helper: None,
    };
    let mut journey = Journey::new(new, "main", 1);
    journey.picture = Some(parse_picture(PICTURE).unwrap());
    journey.stage = Stage::Confirm;
    journey.status = Status::NeedsYou {
        need: Need::Confirm,
    };
    journey
}

#[test]
fn das_handy_sieht_keinen_ordner_und_nur_das_neueste() {
    let project = Path::new("/heim/mia/rezepte");
    let mut j = journey(project);
    for i in 0..20 {
        j.note(i, LogKind::TaskDone, format!("Schritt {i}"));
    }
    j.status = Status::NeedsYou {
        need: Need::Problem {
            message: format!(
                "Der Ordner fehlt: {} {}",
                project.display(),
                "x".repeat(9_000)
            ),
        },
    };
    j.trial = Some(Report {
        commit: "abc".into(),
        ..Report::default()
    });
    let view = j.from_afar();
    let text = view.to_string();
    assert!(!text.contains("/heim/mia"), "{text}");
    assert!(!text.contains("geheime Idee"));
    assert_eq!(view["log"].as_array().unwrap().len(), 8);
    assert_eq!(view["log"][0]["detail"], "Schritt 19");
    assert_eq!(view["status"]["need"], "problem");
    assert!(view["status"]["message"].as_str().unwrap().len() < 2_100);
    assert_eq!(view["trial"]["commit"], "");
}

#[test]
fn auch_mit_schraegstrichen_geschrieben_bleibt_der_ordner_verborgen() {
    let mut j = journey(Path::new(r"C:\heim\mia\rezepte"));
    j.status = Status::NeedsYou {
        need: Need::Problem {
            message: r"C:/heim/mia/rezepte/a.js und C:\heim\mia\rezepte\b.js".into(),
        },
    };
    let message = &j.from_afar()["status"]["message"];
    assert_eq!(message, r"Rezeptbuch/a.js und Rezeptbuch\b.js");
}

#[test]
fn eine_auswahl_wird_zum_bestaetigten_bild() {
    let j = journey(Path::new("/p"));
    let picture = j.picture.unwrap();
    let chosen = picture.choose(&picture.mark(), &[0, 1], &[1]).unwrap();
    let titles: Vec<_> = chosen.features.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(titles, ["Anlegen", "Suchen"]);
    assert_eq!(chosen.later, ["Einkaufsliste", "Drucken"]);
    assert_eq!(chosen.questions[0].decided(), Some("Nein"));
}

#[test]
fn eine_auswahl_zu_einem_alten_bild_gilt_nicht() {
    let old = journey(Path::new("/p")).picture.unwrap();
    let mut new = old.clone();
    new.features[0].title = "Löschen".into();
    assert!(new.choose(&old.mark(), &[0], &[0]).is_err());
    assert!(old.choose(&old.mark(), &[], &[0]).is_err(), "nichts übrig");
    assert!(old.choose(&old.mark(), &[0], &[]).is_err(), "Antwort fehlt");
    assert!(
        old.choose(&old.mark(), &[0], &[7]).is_err(),
        "keine Antwort"
    );
}

#[test]
fn weitermachen_uebergeht_keine_entscheidung() {
    let mut j = journey(Path::new("/p"));
    assert!(j.can_continue().is_err(), "Bild");
    j.status = Status::NeedsYou {
        need: Need::Stuck {
            tasks: vec![StuckTask {
                id: "a".into(),
                title: "A".into(),
                reason: String::new(),
                ways: Vec::new(),
            }],
        },
    };
    assert!(j.can_continue().is_err() && j.is_stuck().is_ok());
    j.status = Status::NeedsYou {
        need: Need::Keys {
            services: vec!["Karten".into()],
        },
    };
    assert!(j.can_continue().is_err(), "Schlüssel nur am Rechner");
    j.status = Status::Paused;
    assert!(j.can_continue().is_ok() && j.is_stuck().is_err());
    j.status = Status::Waiting {
        until: i64::MAX,
        reason: WaitReason::Limit,
    };
    assert!(j.can_continue().is_ok(), "nicht warten müssen");
    j.status = Status::Working;
    assert!(j.can_continue().is_err());
}

#[test]
fn bilder_kommen_in_stuecken_und_nur_aus_dem_probelauf() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(".devwerft").join("probelauf");
    fs::create_dir_all(&folder).unwrap();
    let image: Vec<u8> = (0..300_001).map(|i| (i % 251) as u8).collect();
    fs::write(folder.join("start.png"), &image).unwrap();
    fs::write(dir.path().join("geheim.png"), "x").unwrap();

    let mut whole = Vec::new();
    let mut marks = Vec::new();
    while whole.len() < image.len() {
        let piece = picture_piece(dir.path(), "start.png", whole.len()).unwrap();
        assert_eq!(piece.total, image.len());
        assert!(!piece.data.is_empty() && whole.len().is_multiple_of(3));
        assert!(serde_json::to_string(&piece).unwrap().len() < 200_000);
        marks.push(piece.mark);
        whole.extend(piece.data);
    }
    assert_eq!(whole, image);
    marks.dedup();
    assert_eq!(marks.len(), 1);
    let past_the_end = picture_piece(dir.path(), "start.png", usize::MAX).unwrap();
    assert!(past_the_end.data.is_empty());
    for name in ["../../geheim.png", "fehlt.png", "ergebnis.json"] {
        assert!(picture_piece(dir.path(), name, 0).is_err(), "{name}");
    }
}

#[test]
fn erklaert_wird_nur_eine_frage_zum_gezeigten_bild() {
    let picture = journey(Path::new("/p")).picture.unwrap();
    let choice = picture.question(&picture.mark(), 0).unwrap();
    assert_eq!(choice.question, picture.questions[0].question);
    assert_eq!(choice.options[1].label, "Nein");
    assert_eq!(
        choice.topic,
        format!("{}: {}", picture.title, picture.summary)
    );
    assert!(picture.question("alt", 0).is_err(), "anderes Bild");
    assert!(picture.question(&picture.mark(), 9).is_err(), "keine Frage");
}
