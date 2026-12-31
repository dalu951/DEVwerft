//! Verlauf durchsuchen und aufräumen (ADR-0066).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use devwerft_core::attachments::{AttachmentStore, Selection};
use devwerft_core::flow::{FlowEvent, FlowRequest};
use devwerft_core::harness::{Autonomy, HarnessKind, SessionEvent, Tokens};
use devwerft_core::history::{
    Archive, FlowRecord, FlowStore, HistoryError, HistoryStore, Item, ItemRef, Kind, SessionRecord,
    SessionStatus, Summary, UsageEntry, UsageLedger,
};

const DAY: i64 = 86_400;

/// Zeitmessungen mit Tausenden Dateien laufen nacheinander. Gleichzeitig messen
/// sie auf langsamen Rechnern nur, wie sie sich gegenseitig bremsen.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

fn within(start: Instant, seconds: u64) {
    let took = start.elapsed();
    assert!(took < Duration::from_secs(seconds), "dauerte {took:?}");
}

struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn archive(&self) -> Archive {
        Archive::new(
            self.dir.path(),
            &self.path("cache/verlauf.sqlite"),
            &self.path("config/verlauf.json"),
        )
    }

    fn session(&self, id: &str, project: &str, at: i64, task: &str, answer: &str) {
        let mut record = SessionRecord::new(id, project.into(), HarnessKind::Claude, at);
        record.begin_turn(task, at);
        record.apply(
            &SessionEvent::Text {
                text: answer.into(),
            },
            at,
        );
        record.apply(
            &SessionEvent::Finished {
                success: true,
                summary: answer.into(),
                session_id: Some(format!("agent-{id}")),
                cost_usd: Some(0.5),
                tokens: None,
            },
            at,
        );
        HistoryStore::new(&self.path("history"))
            .save(&record)
            .unwrap();
    }

    fn flow(&self, id: &str, project: &str, at: i64, goal: &str, plan: &str) {
        let request = FlowRequest {
            harness: HarnessKind::Codex,
            workdir: project.into(),
            goal: goal.into(),
            ..flow_request()
        };
        let mut record = FlowRecord::new(id, &request, goal, at);
        record.apply(&FlowEvent::Plan { text: plan.into() }, at);
        record.apply(
            &FlowEvent::Finished {
                success: true,
                summary: "Fertig gebaut.".into(),
                branch: Some("feat/export".into()),
                commit: None,
                pr_url: None,
            },
            at,
        );
        FlowStore::new(&self.path("flows")).save(&record).unwrap();
    }
}

fn flow_request() -> FlowRequest {
    serde_json::from_value(serde_json::json!({
        "harness": "codex", "workdir": "/p", "goal": "x", "autonomy": Autonomy::Careful,
        "publish": false,
    }))
    .unwrap()
}

fn ids(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.summary.id()).collect()
}

fn session(id: &str) -> ItemRef {
    ItemRef {
        kind: Kind::Session,
        id: id.into(),
    }
}

fn marked(item: &Item) -> Vec<&str> {
    item.snippet
        .iter()
        .filter(|p| p.hit)
        .map(|p| p.text.as_str())
        .collect()
}

#[test]
fn listet_sitzungen_und_ablaeufe_neueste_zuerst() {
    let p = Place::new();
    p.session("alt", "/p", 100, "Erste", "a");
    p.session("neu", "/p", 300, "Zweite", "b");
    p.session("fremd", "/q", 400, "Dritte", "c");
    p.flow("ablauf", "/p", 200, "Export bauen", "Plan");
    let archive = p.archive();

    let all = archive.list(None, None, &[]).unwrap();
    assert_eq!(ids(&all), ["fremd", "neu", "ablauf", "alt"]);
    let own = archive.list(None, Some(Path::new("/p")), &[]).unwrap();
    assert_eq!(ids(&own), ["neu", "ablauf", "alt"]);
    let flows = archive.list(Some(Kind::Flow), None, &[]).unwrap();
    assert_eq!(ids(&flows), ["ablauf"]);
    // Dieselbe Kurzform wie bisher.
    let Summary::Session(summary) = &own[0].summary else {
        panic!("Sitzung erwartet")
    };
    assert_eq!(
        *summary,
        HistoryStore::new(&p.path("history")).list(Path::new("/p"), &[])[0]
    );
}

#[test]
fn folgt_den_dateien() {
    let p = Place::new();
    let archive = p.archive();
    assert!(archive.list(None, None, &[]).unwrap().is_empty());

    p.session("s1", "/p", 100, "Erste", "Apfelkuchen");
    p.session("s2", "/p", 200, "Zweite", "Birnen");
    assert_eq!(archive.search("Apfelkuchen", None, &[]).unwrap().len(), 1);

    // Geändert, gelöscht und unlesbar.
    p.session("s1", "/p", 300, "Erste", "Kirschtorte");
    fs::remove_file(p.path("history/s2.json")).unwrap();
    fs::write(p.path("history/kaputt.json"), "{").unwrap();
    assert_eq!(ids(&archive.list(None, None, &[]).unwrap()), ["s1"]);
    assert!(archive.search("Apfelkuchen", None, &[]).unwrap().is_empty());
    assert!(archive.search("Birnen", None, &[]).unwrap().is_empty());
    assert_eq!(archive.search("Kirschtorte", None, &[]).unwrap().len(), 1);
}

#[test]
fn laufende_bleiben_laufend_verwaiste_sind_unterbrochen() {
    let p = Place::new();
    let mut record = SessionRecord::new("s1", "/p".into(), HarnessKind::Claude, 1);
    record.begin_turn("Los", 1);
    HistoryStore::new(&p.path("history")).save(&record).unwrap();
    let status = |live: &[String]| match &p.archive().list(None, None, live).unwrap()[0].summary {
        Summary::Session(s) => s.status,
        Summary::Flow(f) => f.status,
    };
    assert_eq!(status(&["s1".into()]), SessionStatus::Running);
    assert_eq!(status(&[]), SessionStatus::Interrupted);
}

#[test]
fn findet_einen_satz_in_einer_alten_sitzung() {
    let p = Place::new();
    for i in 0..30 {
        p.session(
            &format!("s{i}"),
            "/p",
            1_000 + i,
            "Kleine Änderung",
            "Erledigt.",
        );
    }
    let long = format!(
        "{} Die Größenprüfung lehnt Uploads über 20 MB mit Status 413 ab. {}",
        "Vorher. ".repeat(400),
        "Nachher. ".repeat(400)
    );
    p.session("alt", "/p", 1, "Uploads begrenzen", &long);
    p.flow("ablauf", "/p", 2, "Rechnungen", "Zuerst das Lesemodell.");
    let archive = p.archive();
    let find = |q: &str| archive.search(q, None, &[]).unwrap();

    let hits = find("lehnt Uploads über 20 MB mit Status 413 ab");
    assert_eq!(ids(&hits), ["alt"]);
    let text: String = hits[0].snippet.iter().map(|p| p.text.as_str()).collect();
    assert!(text.contains("lehnt Uploads über 20 MB"), "{text}");
    assert!(text.chars().count() < 220, "{text}");

    // Wortteile, andere Schreibweise und Umlaute.
    assert_eq!(ids(&find("größenprüf")), ["alt"]);
    assert_eq!(ids(&find("GRÖßENPRÜF")), ["alt"]);
    assert_eq!(ids(&find("prufung")), ["alt"]);
    assert_eq!(marked(&find("prufung")[0]), ["prüfung"]);
    // Alle Wörter müssen vorkommen, die Reihenfolge ist gleich.
    assert_eq!(ids(&find("413 begrenzen")), ["alt"]);
    assert!(find("413 Lesemodell").is_empty());
    assert_eq!(ids(&find("Lesemodell")), ["ablauf"]);
    assert_eq!(ids(&find("feat/export")), ["ablauf"]);
    // Als Wortgruppe zählt die Reihenfolge.
    assert_eq!(ids(&find("\"Status 413\"")), ["alt"]);
    assert_eq!(ids(&find("„Status 413“")), ["alt"]);
    assert!(find("\"413 Status\"").is_empty());
}

#[test]
fn kurze_woerter_und_sonderzeichen_brechen_die_suche_nicht() {
    let p = Place::new();
    p.session(
        "s1",
        "/p",
        1,
        "CI reparieren",
        "Der Rabatt von 5% gilt in a_b.",
    );
    p.session("s2", "/p", 2, "Anderes", "Nichts davon, axb und 50 Euro.");
    let archive = p.archive();
    let find = |q: &str| {
        let hits = archive.search(q, None, &[]).unwrap();
        ids(&hits).iter().map(|s| s.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(find("ci"), ["s1"]);
    assert_eq!(find("5%"), ["s1"]);
    assert_eq!(find("ci Rabatt"), ["s1"]);
    assert_eq!(find("a_b"), ["s1"]);
    assert_eq!(find("a_"), ["s1"]);
    for harmless in ["", "  ", "\"", "\"\"", "\0"] {
        assert!(find(harmless).is_empty(), "{harmless:?}");
    }
    for odd in [
        "AND",
        "title:x",
        "x* OR y",
        "(",
        "NEAR(a b)",
        "'; DROP",
        "\\",
    ] {
        find(odd);
    }
    let short = archive.search("5%", None, &[]).unwrap();
    assert_eq!(marked(&short[0]), ["5%"]);
}

#[test]
fn suche_bleibt_auf_wunsch_im_projekt() {
    let p = Place::new();
    p.session("hier", "/p", 1, "Semikolon", "x");
    p.session("dort", "/q", 2, "Semikolon", "x");
    let archive = p.archive();
    assert_eq!(archive.search("Semikolon", None, &[]).unwrap().len(), 2);
    let here = archive
        .search("Semikolon", Some(Path::new("/p")), &[])
        .unwrap();
    assert_eq!(ids(&here), ["hier"]);
}

#[test]
fn beschaedigtes_verzeichnis_baut_sich_neu_auf() {
    let p = Place::new();
    p.session("s1", "/p", 1, "Semikolon", "x");
    fs::create_dir_all(p.path("cache")).unwrap();
    fs::write(p.path("cache/verlauf.sqlite"), "kein SQLite".repeat(500)).unwrap();
    assert_eq!(p.archive().search("Semikolon", None, &[]).unwrap().len(), 1);
}

#[test]
fn verzeichnis_gehoert_nur_dem_nutzer_und_vergisst_entferntes() {
    let p = Place::new();
    p.session("s1", "/p", 1, "Geheimes Vorhaben Zitronenfalter", "x");
    let archive = p.archive();
    archive.refresh().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = p.path("cache/verlauf.sqlite");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    archive.discard(&session("s1")).unwrap();
    archive.purge(None).unwrap();
    archive.refresh().unwrap();
    let everything: Vec<u8> = fs::read_dir(p.path("cache"))
        .unwrap()
        .flat_map(|e| fs::read(e.unwrap().path()).unwrap())
        .collect();
    let text = String::from_utf8_lossy(&everything);
    assert!(!text.contains("Zitronenfalter"));
}

#[test]
fn papierkorb_hin_und_zurueck() {
    let p = Place::new();
    p.session("s1", "/p", 100, "Semikolon", "x");
    p.session("s2", "/p", 200, "Komma", "x");
    let archive = p.archive();
    archive.discard(&session("s1")).unwrap();

    assert_eq!(ids(&archive.list(None, None, &[]).unwrap()), ["s2"]);
    assert!(archive.search("Semikolon", None, &[]).unwrap().is_empty());
    assert_eq!(ids(&archive.trash().unwrap()), ["s1"]);
    let amounts = archive.amounts().unwrap();
    assert_eq!((amounts.history.items, amounts.trash.items), (1, 1));
    assert!(amounts.trash.bytes > 0);

    archive.restore(&session("s1")).unwrap();
    assert!(archive.trash().unwrap().is_empty());
    assert_eq!(archive.search("Semikolon", None, &[]).unwrap().len(), 1);

    let rule = archive.rule().unwrap();
    assert!(matches!(
        archive.restore(&session("gibtesnicht")),
        Err(HistoryError::NotFound)
    ));
    assert_eq!(archive.rule().unwrap(), rule);
    assert!(matches!(
        archive.discard(&session("gibtesnicht")),
        Err(HistoryError::NotFound)
    ));
    assert!(matches!(
        archive.discard(&session("../s2")),
        Err(HistoryError::InvalidId)
    ));
}

#[test]
fn zurueckholen_ueberschreibt_nichts() {
    let p = Place::new();
    p.session("s1", "/p", 100, "Alt", "x");
    let archive = p.archive();
    archive.discard(&session("s1")).unwrap();
    p.session("s1", "/p", 200, "Neu", "x");
    assert!(matches!(
        archive.restore(&session("s1")),
        Err(HistoryError::Exists)
    ));
    assert_eq!(
        archive.list(None, None, &[]).unwrap()[0].summary.title(),
        "Neu"
    );
    assert_eq!(archive.trash().unwrap()[0].summary.title(), "Alt");
}

#[test]
fn endgueltig_entfernt_wird_nur_aus_dem_papierkorb() {
    let p = Place::new();
    for id in ["s1", "s2", "s3"] {
        p.session(id, "/p", 100, "Titel", "x");
    }
    let archive = p.archive();
    archive.discard(&session("s1")).unwrap();
    archive.discard(&session("s2")).unwrap();
    // `s3` liegt nicht im Papierkorb und bleibt.
    let removed = archive
        .purge(Some(&[session("s1"), session("s3")]))
        .unwrap();
    assert_eq!(removed, 1);
    assert_eq!(ids(&archive.trash().unwrap()), ["s2"]);
    assert_eq!(archive.purge(None).unwrap(), 1);
    assert!(archive.trash().unwrap().is_empty());
    assert_eq!(ids(&archive.list(None, None, &[]).unwrap()), ["s3"]);
}

#[test]
fn aufraeumen_verschiebt_nur_und_nur_auf_wunsch() {
    let p = Place::new();
    let now = 1_000 * DAY;
    p.session("alt", "/p", now - 100 * DAY, "Alt", "x");
    p.session("alt-laeuft", "/p", now - 100 * DAY, "Läuft", "x");
    p.session("neu", "/p", now - 5 * DAY, "Neu", "x");
    p.flow("alt-ablauf", "/p", now - 91 * DAY, "Ablauf", "x");
    let archive = p.archive();
    let live = ["alt-laeuft".to_string()];

    // Ohne Regel geschieht nichts.
    assert_eq!(archive.tidy(now, &live).unwrap(), 0);

    let (due, amount) = archive.due(90, now, &live).unwrap();
    assert_eq!((due.len(), amount.items), (2, 2));
    assert_eq!(archive.list(None, None, &live).unwrap().len(), 4);

    archive.set_rule(Some(90)).unwrap();
    assert_eq!(archive.tidy(now, &live).unwrap(), 2);
    assert_eq!(
        ids(&archive.list(None, None, &live).unwrap()),
        ["neu", "alt-laeuft"]
    );
    assert_eq!(archive.trash().unwrap().len(), 2);

    // Zurückgeholtes bleibt, auch wenn es alt ist.
    archive.restore(&session("alt")).unwrap();
    assert_eq!(archive.tidy(now, &live).unwrap(), 0);
    // Wer es danach selbst entfernt, meint es so.
    archive.discard(&session("alt")).unwrap();
    assert!(archive.rule().unwrap().kept.is_empty());

    archive.set_rule(None).unwrap();
    assert_eq!(archive.tidy(now + 500 * DAY, &[]).unwrap(), 0);
}

#[test]
fn unlesbare_regel_raeumt_nichts_weg() {
    let p = Place::new();
    p.session("alt", "/p", 1, "Alt", "x");
    fs::create_dir_all(p.path("config")).unwrap();
    fs::write(p.path("config/verlauf.json"), "{").unwrap();
    let archive = p.archive();
    assert_eq!(archive.tidy(1_000 * DAY, &[]).unwrap(), 0);
    assert_eq!(archive.list(None, None, &[]).unwrap().len(), 1);
    archive.set_rule(Some(30)).unwrap();
    assert_eq!(archive.rule().unwrap().after_days, Some(30));
    let kept = devwerft_core::damaged::list(&[p.path("config")]);
    assert_eq!(fs::read_to_string(&kept[0].copy).unwrap(), "{");
}

#[test]
fn verbrauch_bleibt_nach_dem_aufraeumen_gleich() {
    let p = Place::new();
    let ledger = UsageLedger::new(&p.path("usage.jsonl"));
    for i in 0..5 {
        p.session(&format!("s{i}"), "/p", i * DAY, "Titel", "x");
        ledger
            .record(&UsageEntry {
                at: i * DAY,
                project: "/p".into(),
                harness: HarnessKind::Claude,
                model: None,
                cost_usd: Some(0.5),
                tokens: Some(Tokens {
                    input: 10,
                    output: 5,
                }),
                kind: Some("session".into()),
                phases: Default::default(),
            })
            .unwrap();
    }
    let before = ledger.summary(None, None);
    let archive = p.archive();
    archive.set_rule(Some(30)).unwrap();
    assert_eq!(archive.tidy(1_000 * DAY, &[]).unwrap(), 5);
    assert_eq!(archive.purge(None).unwrap(), 5);
    assert_eq!(ledger.summary(None, None), before);
    assert_eq!(before.total.cost_usd, 2.5);
}

/// Abnahme: 5.000 Sitzungen, Liste und Suche unter einer Sekunde.
#[test]
fn fuenftausend_sitzungen_bleiben_schnell() {
    let _turn = alone();
    let p = Place::new();
    let dir = p.path("history");
    fs::create_dir_all(&dir).unwrap();
    let mut record = SessionRecord::new("x", "/p".into(), HarnessKind::Claude, 0);
    record.begin_turn("Kleine Änderung an der Oberfläche", 0);
    for i in 0..20 {
        record.apply(
            &SessionEvent::Text {
                text: format!("Schritt {i}: Ich passe die Komponente an und prüfe sie."),
            },
            0,
        );
    }
    for i in 0..5_000 {
        record.id = format!("s{i}");
        record.updated_at = i;
        if i == 17 {
            record.apply(
                &SessionEvent::Text {
                    text: "Das Zeitlimit steht jetzt auf neunzig Sekunden.".into(),
                },
                i,
            );
        } else if i == 18 {
            record.entries.pop();
        }
        let text = serde_json::to_string(&record).unwrap();
        fs::write(dir.join(format!("s{i}.json")), text).unwrap();
    }
    let archive = p.archive();
    let timed = |what: &str, limit: Option<u64>, run: &dyn Fn() -> usize| {
        let start = Instant::now();
        let n = run();
        println!("{what}: {:?}", start.elapsed());
        if let Some(limit) = limit {
            let took = start.elapsed();
            assert!(took < Duration::from_millis(limit), "{what}: {took:?}");
        }
        n
    };
    timed("erster Aufbau der Liste", None, &|| {
        archive.list(None, None, &[]).unwrap().len()
    });
    timed("erster Aufbau der Suche", None, &|| {
        archive.refresh().unwrap();
        0
    });
    let listed = timed("Liste", Some(1_000), &|| {
        archive.list(None, None, &[]).unwrap().len()
    });
    assert_eq!(listed, 5_000);
    let found = timed("Suche", Some(1_000), &|| {
        let hits = archive
            .search("Zeitlimit steht jetzt auf neunzig Sekunden", None, &[])
            .unwrap();
        assert_eq!(ids(&hits), ["s17"]);
        hits.len()
    });
    assert_eq!(found, 1);
}

#[test]
fn viele_eintraege_wandern_zuegig_und_werden_gruendlich_vergessen() {
    let _turn = alone();
    let p = Place::new();
    let filler = "Lager Rechnung Filter Tabelle ".repeat(60);
    for i in 0..1_500 {
        p.session(
            &format!("s{i}"),
            "/p",
            DAY,
            "Zitronenfalter",
            &format!("{filler}{i}"),
        );
    }
    let archive = p.archive();
    archive.refresh().unwrap();
    archive.set_rule(Some(30)).unwrap();

    // Früher löschte das Verzeichnis jeden Text einzeln und sperrte Minuten.
    let start = Instant::now();
    assert_eq!(archive.tidy(100 * DAY, &[]).unwrap(), 1_500);
    assert_eq!(archive.trash().unwrap().len(), 1_500);
    assert!(archive.list(None, None, &[]).unwrap().is_empty());
    assert!(
        archive
            .search("Zitronenfalter", None, &[])
            .unwrap()
            .is_empty()
    );
    within(start, 10);

    // Zurückgeholtes ist gleich wieder auffindbar.
    archive.restore(&session("s7")).unwrap();
    assert_eq!(
        ids(&archive.search("Zitronenfalter", None, &[]).unwrap()),
        ["s7"]
    );
    archive.discard(&session("s7")).unwrap();

    let start = Instant::now();
    assert_eq!(archive.purge(None).unwrap(), 1_500);
    within(start, 20);
    let left: Vec<u8> = fs::read_dir(p.path("cache"))
        .unwrap()
        .flat_map(|e| fs::read(e.unwrap().path()).unwrap())
        .collect();
    assert!(!String::from_utf8_lossy(&left).contains("Zitronenfalter"));
}

#[test]
fn geaenderte_sitzung_ersetzt_ihren_alten_text() {
    let p = Place::new();
    p.session("s1", "/p", 1, "Titel", "Semikolon");
    let archive = p.archive();
    assert_eq!(archive.search("Semikolon", None, &[]).unwrap().len(), 1);
    p.session("s1", "/p", 2, "Titel", "Tabulator statt Komma");
    assert!(archive.search("Semikolon", None, &[]).unwrap().is_empty());
    assert_eq!(archive.search("Tabulator", None, &[]).unwrap().len(), 1);
    // Wird die Datei unlesbar, verschwindet der Eintrag aus der Suche.
    fs::write(p.path("history/s1.json"), "{").unwrap();
    assert!(archive.search("Tabulator", None, &[]).unwrap().is_empty());
}

/// Anhänge gehören zum Eintrag, solange er sich zurückholen lässt (ADR-0065).
#[test]
fn papierkorb_behaelt_anhaenge_bis_zum_endgueltigen_loeschen() {
    let place = Place::new();
    let archive = place.archive();
    let files = AttachmentStore::new(&place.path("anhaenge"));
    let choose = |set: &str| Selection {
        set: set.into(),
        files: vec![files.add_bytes(set, "notiz.txt", b"wichtig").unwrap().name],
    };

    let mut session = SessionRecord::new("s1", "/p".into(), HarnessKind::Claude, 1);
    session.begin_turn("Baue", 1);
    session.attach(&choose("a"));
    HistoryStore::new(&place.path("history"))
        .save(&session)
        .unwrap();
    let request = FlowRequest {
        attachments: Some(choose("b")),
        ..flow_request()
    };
    FlowStore::new(&place.path("flows"))
        .save(&FlowRecord::new("f1", &request, "x", 1))
        .unwrap();
    let both = HashSet::from(["a".to_string(), "b".to_string()]);
    let items = [(Kind::Session, "s1"), (Kind::Flow, "f1")].map(|(kind, id)| ItemRef {
        kind,
        id: id.into(),
    });
    assert_eq!(archive.attachment_sets().unwrap(), both);
    assert!(archive.trashed_attachments().unwrap().is_empty());

    for item in &items {
        archive.discard(item).unwrap();
    }
    assert_eq!(archive.trashed_attachments().unwrap(), both);
    // So räumt die App beim Start auf.
    files.sweep(&archive.attachment_sets().unwrap(), Duration::ZERO);
    archive.restore(&items[0]).unwrap();
    assert_eq!(files.list("a").unwrap().len(), 1);
    assert_eq!(files.list("b").unwrap().len(), 1);

    archive.purge(None).unwrap();
    assert_eq!(
        archive.attachment_sets().unwrap(),
        HashSet::from(["a".to_string()])
    );
    files.sweep(&archive.attachment_sets().unwrap(), Duration::ZERO);
    assert_eq!(files.list("a").unwrap().len(), 1);
    assert!(files.list("b").unwrap().is_empty());

    // Im Zweifel gilt nichts als herrenlos.
    fs::write(place.path("papierkorb/flows/kaputt.json"), "{").unwrap();
    assert!(archive.attachment_sets().is_err());
}
