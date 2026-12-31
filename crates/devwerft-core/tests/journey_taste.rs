//! Vorlieben über Produkte hinweg (ADR-0146).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::design::{self, DesignChoice, Mode, TextSize, styles};
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Journey, LogKind, NewJourney, ProductPicture, Question, Stage, Storage, TasteError, TasteStore,
    Topic, dress, wished,
};
use devwerft_core::uptime;
use tempfile::TempDir;

struct Desk {
    dir: TempDir,
    store: TasteStore,
}

impl Desk {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let store = TasteStore::new(&dir.path().join("vorlieben.json"));
        Self { dir, store }
    }

    fn product(&self, name: &str, idea: &str, created: i64) -> Journey {
        let project = self.dir.path().join(name);
        fs::create_dir_all(&project).unwrap();
        let new = NewJourney {
            project,
            name: name.into(),
            idea: idea.into(),
            harness: HarnessKind::Claude,
            language: "de".into(),
            trust: false,
            hooks: false,
            helper: None,
        };
        Journey::new(new, "main", created)
    }

    fn topic(&self, all: &[Journey]) -> Option<Topic> {
        self.store.suggestion(all, None).unwrap().map(|s| s.topic)
    }

    fn ids(&self) -> Vec<String> {
        let all = self.store.list().unwrap();
        all.into_iter().map(|l| l.id).collect()
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("vorlieben.json")
    }
}

fn topics(all: &[Topic]) -> BTreeSet<Topic> {
    all.iter().copied().collect()
}

#[test]
fn versteht_wuensche_in_beiden_sprachen() {
    use Topic::*;
    for (text, expected) in [
        (
            "Große Schrift, keine Anmeldung, alles auf Deutsch.",
            &[LargeText, NoLogin, German][..],
        ),
        (
            "Ein Rezeptbuch ohne Anmeldung mit großer Schrift",
            &[LargeText, NoLogin],
        ),
        ("Kannst du die Schrift größer machen?", &[LargeText]),
        ("Kannst du größere Schrift nehmen?", &[LargeText]),
        ("Die Schrift soll viel größer sein", &[LargeText]),
        ("Dunkler Hintergrund und keine Werbung", &[Dark, NoTracking]),
        (
            "Bitte im Dark Mode, without ads and no login",
            &[Dark, NoLogin, NoTracking],
        ),
        (
            "Large text, high contrast, no animations.",
            &[LargeText, HighContrast, NoMotion],
        ),
        (
            "Es muss auch ohne Internet am Handy gehen",
            &[Offline, Phone],
        ),
        (
            "Schlichtes Aussehen ohne Emojis, bitte duzen",
            &[Plain, NoEmoji, Informal],
        ),
        ("Die Leute mit „Sie“ ansprechen", &[Formal]),
    ] {
        assert_eq!(wished(text), topics(expected), "{text}");
    }
}

#[test]
fn erkennt_was_kein_wunsch_ist() {
    for text in [
        "Keine große Schrift",
        "Nicht ohne Anmeldung",
        "Eine große Auswahl an Schriften",
        // Frage des Agenten samt Antwort
        "Soll es einen dunklen Hintergrund haben? Nein",
        // Umschalten ist eine Funktion
        "Ein Dunkelmodus zum Umschalten",
        "Übersetzt Texte von Englisch auf Deutsch, auch auf Englisch",
        "Meine Adresse ist Lindenweg 4, ich heiße Mia Berger, Schlüssel sk-ant-abcdefghijklmnopqrstuvwxyz",
        "",
    ] {
        assert_eq!(wished(text), BTreeSet::new(), "{text}");
    }
}

/// Wer eine Beispielidee anklickt, hat das nicht selbst gesagt.
#[test]
fn beispielideen_verraten_keine_vorliebe() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/i18n/messages");
    let text = fs::read_to_string(root.join("examples.ts")).unwrap();
    for line in text.lines().filter(|l| l.trim().starts_with('"')) {
        assert_eq!(wished(line), BTreeSet::new(), "{line}");
    }
}

/// Der Satz, den die Oberfläche zum Merken anbietet, bedeutet genau sein Thema.
#[test]
fn jeder_vorgeschlagene_satz_passt_zu_seinem_thema() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/i18n/messages");
    let text = fs::read_to_string(root.join("taste.ts")).unwrap();
    for topic in Topic::ALL {
        let key = serde_json::to_string(&topic).unwrap();
        let key = format!("\"taste.topic.{}\": ", key.trim_matches('"'));
        let lines: Vec<&str> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix(&key))
            .collect();
        assert_eq!(lines.len(), 2, "{key}");
        for line in lines {
            assert_eq!(wished(line), topics(&[topic]), "{line}");
        }
    }
}

#[test]
fn fragt_erst_beim_zweiten_produkt_und_merkt_nichts_ohne_ja() {
    let desk = Desk::new();
    let mut a = desk.product("Rezepte", "Ein Rezeptbuch mit großer Schrift", 1);
    a.wishes
        .push("Die Schrift soll größer sein. Große Schrift!".into());
    assert_eq!(desk.topic(std::slice::from_ref(&a)), None);

    let mut b = desk.product("Garten", "Ein Gießplan", 2);
    b.note(3, LogKind::WishPlanned, "Bitte größere Schrift");
    let c = desk.product("Verein", "Eine Liste", 3);
    let all = [b.clone(), a.clone(), c.clone()];
    let found = desk.store.suggestion(&all, None).unwrap().unwrap();
    assert_eq!(found.topic, Topic::LargeText);
    assert_eq!(found.products, ["Rezepte", "Garten"]);
    // Beim dritten Produkt geht es nicht darum.
    let there = |j: &Journey| desk.store.suggestion(&all, Some(&j.project)).unwrap();
    assert!(there(&b).is_some() && there(&c).is_none());

    assert!(!desk.file().exists());
    assert!(desk.store.list().unwrap().is_empty());
    desk.store.add("Große Schrift").unwrap();
    assert_eq!(desk.store.list().unwrap()[0].topic, Some(Topic::LargeText));
    assert_eq!(desk.topic(&all), None);
}

#[test]
fn abgelehntes_und_geloeschtes_kommt_nicht_wieder() {
    let desk = Desk::new();
    let all = [
        desk.product("A", "Ohne Anmeldung, dunkles Design", 1),
        desk.product("B", "Ohne Anmeldung, dunkles Design", 2),
    ];
    assert_eq!(desk.topic(&all), Some(Topic::Dark));
    desk.store.decline(Topic::Dark).unwrap();
    assert_eq!(desk.topic(&all), Some(Topic::NoLogin));
    desk.store.add("Keine Anmeldung").unwrap();
    desk.store.remove(&desk.ids()[0]).unwrap();
    assert_eq!(desk.topic(&all), None);
}

#[test]
fn das_gegenteil_einer_vorliebe_wird_nicht_vorgeschlagen() {
    let desk = Desk::new();
    let all = [
        desk.product("A", "Dunkles Design", 1),
        desk.product("B", "Dunkles Design", 2),
    ];
    desk.store.add("Helles Aussehen").unwrap();
    assert_eq!(desk.topic(&all), None);
}

#[test]
fn ein_vorschlag_enthaelt_nichts_aus_den_wuenschen() {
    let desk = Desk::new();
    let secret = "Große Schrift für Oma Berger, Lindenweg 4, mia@example.org, Schlüssel sk-ant-abcdefghijklmnopqrstuvwxyz";
    let all = [desk.product("A", secret, 1), desk.product("B", secret, 2)];
    let found = desk.store.suggestion(&all, None).unwrap();
    let text = serde_json::to_string(&found).unwrap();
    assert_eq!(text, r#"{"topic":"large-text","products":["A","B"]}"#);
}

#[test]
fn das_aussehen_zaehlt_nur_wenn_es_jemand_geaendert_hat() {
    let desk = Desk::new();
    let all = [desk.product("A", "Liste", 1), desk.product("B", "Liste", 2)];
    let style = |id: &str| styles().into_iter().find(|s| s.id == id).unwrap().choice;
    for j in &all {
        design::write(&j.project, &style("technical")).unwrap();
    }
    assert_eq!(desk.topic(&all), None);
    for j in &all {
        let choice = DesignChoice {
            mode: Mode::Dark,
            ..style("warm")
        };
        design::write(&j.project, &choice).unwrap();
    }
    assert_eq!(desk.topic(&all), Some(Topic::Dark));
}

#[test]
fn eigene_antworten_zaehlen_empfehlungen_und_markierte_stellen_nicht() {
    let desk = Desk::new();
    let asked = |answer: &str| {
        let question = Question {
            question: "Wie soll es sein?".into(),
            options: vec!["Dunkles Design".into(), "Große Schrift".into()],
            recommended: 0,
            answer: Some(answer.into()),
        };
        Some(ProductPicture {
            questions: vec![question],
            ..ProductPicture::default()
        })
    };
    let mut all = [desk.product("A", "Liste", 1), desk.product("B", "Liste", 2)];
    for j in &mut all {
        j.picture = asked("Dunkles Design");
        j.wishes.push(
            "1 markierte Stelle ändern:\n1. Knopf: große Schrift\n\n<marked-places>\nx\n</marked-places>".into(),
        );
    }
    assert_eq!(desk.topic(&all), None);
    for j in &mut all {
        j.picture = asked("Große Schrift");
    }
    assert_eq!(desk.topic(&all), Some(Topic::LargeText));
}

#[test]
fn mit_konten_gilt_keine_anmeldung_nicht_mehr() {
    let desk = Desk::new();
    let mut all = [
        desk.product("A", "Ohne Anmeldung", 1),
        desk.product("B", "Ohne Anmeldung", 2),
    ];
    all[1].picture = Some(ProductPicture {
        storage: Storage::Accounts,
        ..ProductPicture::default()
    });
    assert_eq!(desk.topic(&all), None);
}

#[test]
fn die_liste_laesst_sich_aendern() {
    let desk = Desk::new();
    let store = &desk.store;
    store.add("  Große\n Schrift ").unwrap();
    store.add("Preise immer in Euro").unwrap();
    let all = store.list().unwrap();
    assert_eq!(all[0].text, "Große Schrift");
    assert_eq!(all[1].topic, None);
    assert_ne!(all[0].id, all[1].id);

    assert!(matches!(store.add("große schrift"), Err(TasteError::Known)));
    assert!(matches!(store.add(" "), Err(TasteError::Empty)));
    assert!(matches!(store.add(&"a".repeat(161)), Err(TasteError::Long)));
    let key = "Immer sk-ant-abcdefghijklmnopqrstuvwxyz nehmen";
    assert!(matches!(store.add(key), Err(TasteError::Secret)));

    store.edit(&all[0].id, "Kleine Überschriften").unwrap();
    assert_eq!(store.list().unwrap()[0].topic, None);
    let wishes = [
        desk.product("A", "Große Schrift", 1),
        desk.product("B", "Große Schrift", 2),
    ];
    assert_eq!(desk.topic(&wishes), None);

    assert_eq!(store.chosen(&[all[1].id.clone()]).unwrap(), all[1..]);
    store.remove(&all[1].id).unwrap();
    assert!(matches!(store.remove(&all[1].id), Err(TasteError::Missing)));
    assert!(matches!(store.edit("x", "Neu"), Err(TasteError::Missing)));
    for n in 1..20 {
        store.add(&format!("Regel {n}")).unwrap();
    }
    assert!(matches!(store.add("Zu viel"), Err(TasteError::Full)));
}

#[test]
fn der_agent_erfaehrt_nur_was_fuer_dieses_produkt_gilt() {
    let desk = Desk::new();
    desk.store.add("Große Schrift").unwrap();
    desk.store.add("Preise immer in Euro").unwrap();
    let mut j = desk.product("A", "Liste", 1);
    assert_eq!(j.goal(), "Liste");
    j.taste = desk.store.list().unwrap();
    let goal = j.goal();
    assert!(goal.starts_with("Liste\n") && goal.contains("- Große Schrift\n"));
    assert!(goal.contains("- Preise immer in Euro\n"));
    // Das Handy zeigt sie auch.
    assert_eq!(j.from_afar()["taste"][0]["text"], "Große Schrift");
}

#[test]
fn abschalten_nimmt_auch_das_aussehen_zurueck_und_malt_das_bild_neu() {
    let desk = Desk::new();
    desk.store.add("Große Schrift").unwrap();
    let mut j = desk.product("A", "Liste", 1);
    j.taste = desk.store.list().unwrap();
    let id = j.taste[0].id.clone();
    let choice = dress(DesignChoice::default(), &[Topic::LargeText]);
    assert_eq!(choice.text_size, TextSize::Large);
    design::write(&j.project, &choice).unwrap();

    assert!(j.without(&id).is_err());
    j.stage = Stage::Confirm;
    j.without(&id).unwrap();
    assert!(j.taste.is_empty() && !j.goal().contains("Große"));
    assert_eq!(j.stage, Stage::Picture);
    let now = design::load(&j.project).unwrap().unwrap();
    assert_eq!(now, DesignChoice::default());
    j.stage = Stage::Confirm;
    assert!(j.without(&id).is_err());
}

#[test]
fn ein_dunkel_gewaehlter_stil_bleibt_dunkel() {
    let dark = styles().into_iter().find(|s| s.id == "technical").unwrap();
    assert_eq!(dress(dark.choice, &[Topic::Light]).mode, Mode::Dark);
    let all = [
        Topic::Light,
        Topic::HighContrast,
        Topic::NoMotion,
        Topic::German,
    ];
    let choice = dress(DesignChoice::default(), &all);
    assert!(choice.high_contrast && choice.mode == Mode::Light);
}

/// Was andere im Produkt melden, ist nicht der Wunsch des Menschen (ADR-0154).
#[test]
fn rueckmeldungen_anderer_verraten_keine_vorliebe() {
    let desk = Desk::new();
    let body = serde_json::json!({ "reports": [{
        "id": "00000000-0000-4000-8000-000000000001",
        "text": "Bitte große Schrift", "page": "/", "at": 1
    }]});
    let reports = uptime::parse_reports(&body.to_string()).unwrap();
    let with = |note: &str| {
        ["Eins", "Zwei"].map(|name| {
            let mut journey = desk.product(name, "Eine Liste", 1);
            journey
                .wishes
                .push(uptime::wish(&reports, note, false).unwrap());
            journey
        })
    };
    assert_eq!(desk.topic(&with("")), None);
    assert_eq!(
        desk.topic(&with("Ja, große Schrift")),
        Some(Topic::LargeText)
    );
}
