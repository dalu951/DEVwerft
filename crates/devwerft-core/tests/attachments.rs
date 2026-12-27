//! Ablage der Anhänge (ADR-0065).

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

use devwerft_core::attachments::{
    AttachmentError, AttachmentStore, Kind, MAX_BYTES, MAX_FILES, Selection,
};
use devwerft_core::flow::FlowRequest;
use devwerft_core::harness::{Autonomy, HarnessKind, SessionRequest, build_command};
use devwerft_core::history::{Entry, FlowRecord, FlowStore, HistoryStore, SessionRecord};
use serde_json::{Value, json};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

fn chosen(set: &str, files: &[&str]) -> Selection {
    Selection {
        set: set.into(),
        files: files.iter().map(|f| f.to_string()).collect(),
    }
}

#[test]
fn legt_kopien_ab_und_vergibt_freie_namen() {
    let dir = tempfile::tempdir().unwrap();
    let store = AttachmentStore::new(&dir.path().join("anhaenge"));
    let first = store.add_bytes("a", "image.png", PNG).unwrap();
    assert_eq!(
        (first.name.as_str(), first.kind),
        ("image.png", Kind::Image)
    );
    assert_eq!(
        store.add_bytes("a", "image.png", PNG).unwrap().name,
        "image-2.png"
    );
    // Die Endung richtet sich nach dem Inhalt.
    assert_eq!(
        store.add_bytes("a", "foto.heic", PNG).unwrap().name,
        "foto.png"
    );

    let source = dir.path().join("Mein Text.txt");
    fs::write(&source, "alt").unwrap();
    let copy = store.add_file("a", &source).unwrap();
    assert_eq!(
        (copy.name.as_str(), copy.kind, copy.bytes),
        ("Mein-Text.txt", Kind::Text, 3)
    );
    fs::write(&source, "neu").unwrap();
    let attached = store
        .resolve(&chosen("a", &["Mein-Text.txt", "image.png"]))
        .unwrap();
    assert_eq!(fs::read_to_string(&attached.files[0].0).unwrap(), "alt");
    assert_eq!(attached.files[1].1, Kind::Image);
    assert!(
        attached
            .files
            .iter()
            .all(|(p, _)| p.starts_with(&attached.dir))
    );

    assert_eq!(
        store.image("a", "image.png").unwrap().unwrap().0,
        "image/png"
    );
    assert!(store.image("a", "Mein-Text.txt").unwrap().is_none());
    store.remove("a", "image.png").unwrap();
    store.remove("a", "image.png").unwrap();
    assert_eq!(store.list("a").unwrap().len(), 3);
    assert_eq!(store.everything("a").unwrap().files.len(), 3);
}

#[test]
fn nichts_ausserhalb_des_ordners_ist_erreichbar() {
    let dir = tempfile::tempdir().unwrap();
    let store = AttachmentStore::new(&dir.path().join("anhaenge"));
    fs::write(dir.path().join("geheim.txt"), "x").unwrap();
    store.add_bytes("a", "b.txt", b"x").unwrap();
    for (set, file) in [
        ("..", "geheim.txt"),
        ("a/..", "b.txt"),
        ("", "b.txt"),
        ("a", "../../geheim.txt"),
        ("a", ""),
        ("a", "fehlt.txt"),
        ("b", "b.txt"),
    ] {
        assert!(
            store.resolve(&chosen(set, &[file])).is_err(),
            "{set} {file}"
        );
        assert!(store.image(set, file).is_err(), "{set} {file}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            dir.path().join("geheim.txt"),
            dir.path().join("anhaenge/a/link.txt"),
        )
        .unwrap();
        assert!(store.resolve(&chosen("a", &["link.txt"])).is_err());
        assert_eq!(store.list("a").unwrap().len(), 1);
    }
}

#[test]
fn grenzen_fuer_groesse_und_zahl() {
    let dir = tempfile::tempdir().unwrap();
    let store = AttachmentStore::new(dir.path());
    let big = dir.path().join("gross.bin");
    fs::File::create(&big)
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert!(matches!(
        store.add_file("a", &big),
        Err(AttachmentError::TooLarge(_))
    ));
    assert!(matches!(
        store.add_file("a", dir.path()),
        Err(AttachmentError::NotAFile(_))
    ));
    assert!(store.add_file("a", Path::new("/gibt/es/nicht")).is_err());
    let many = vec!["x.txt"; MAX_FILES + 1];
    assert!(matches!(
        store.resolve(&chosen("a", &many)),
        Err(AttachmentError::TooMany)
    ));
    // Ein Auftrag ohne neue Dateien braucht keinen Ordner.
    assert!(store.resolve(&chosen("leer", &[])).unwrap().dir().is_none());
}

#[test]
fn dateien_ziehen_in_den_ordner_des_produkts_um() {
    let dir = tempfile::tempdir().unwrap();
    let store = AttachmentStore::new(dir.path());
    store.add_bytes("produkt", "logo.png", PNG).unwrap();
    store.add_bytes("neu", "logo.png", PNG).unwrap();
    assert!(
        store
            .hand_over(&chosen("neu", &["logo.png", "fehlt.txt"]), "produkt")
            .is_err()
    );
    assert_eq!(store.list("neu").unwrap().len(), 1);
    let names = store
        .hand_over(&chosen("neu", &["logo.png"]), "produkt")
        .unwrap();
    assert_eq!(names, ["logo-2.png"]);
    assert_eq!(store.list("produkt").unwrap().len(), 2);
    assert!(!dir.path().join("neu").exists());
}

#[test]
fn raeumt_nur_verwaiste_ordner_weg() {
    let dir = tempfile::tempdir().unwrap();
    let store = AttachmentStore::new(dir.path());
    store.add_bytes("benutzt", "a.txt", b"x").unwrap();
    store.add_bytes("verwaist", "a.txt", b"x").unwrap();
    let used = HashSet::from(["benutzt".to_string()]);
    store.sweep(&used, Duration::from_secs(3600));
    assert!(dir.path().join("verwaist").exists());
    store.sweep(&used, Duration::ZERO);
    assert!(!dir.path().join("verwaist").exists());
    assert!(dir.path().join("benutzt").exists());
}

// ---------- Übergabe an die Agenten ----------

/// Ein Auftrag mit Bild, PDF und Text in einem Ordner mit Leerzeichen.
fn order(dir: &Path, harness: HarnessKind) -> SessionRequest {
    let root = dir.join("App Daten");
    let store = AttachmentStore::new(&root);
    store.add_bytes("a", "bild.png", PNG).unwrap();
    store.add_bytes("a", "plan.pdf", b"%PDF-1.7\n").unwrap();
    store.add_bytes("a", "notiz.txt", b"hallo").unwrap();
    SessionRequest {
        harness,
        workdir: dir.to_path_buf(),
        task: "Baue das nach".into(),
        autonomy: Autonomy::Autonomous,
        resume: None,
        ask: false,
        steerable: false,
        attachments: store
            .resolve(&chosen("a", &["bild.png", "plan.pdf", "notiz.txt"]))
            .unwrap(),
    }
}

fn after<'a>(args: &'a [String], option: &str) -> Vec<&'a str> {
    args.windows(2)
        .filter(|w| w[0] == option)
        .map(|w| w[1].as_str())
        .collect()
}

#[test]
fn jeder_agent_bekommt_bilder_in_seinem_format() {
    let dir = tempfile::tempdir().unwrap();
    for harness in HarnessKind::ALL {
        let request = order(dir.path(), harness);
        let folder = request.attachments.dir.display().to_string();
        let image = request.attachments.dir.join("bild.png");
        let image = image.display().to_string();
        // Claude bekommt JSON, darin sind Windows-Pfade maskiert.
        let quoted = serde_json::to_string(&image).unwrap();
        let quoted = quoted.trim_matches('"');
        let command = build_command(&request).unwrap();
        let args = &command.args;
        // Lesen darf jeder den Ordner, und jeder kennt die Pfade.
        assert_eq!(
            command.reads,
            std::slice::from_ref(&request.attachments.dir)
        );
        let told = args
            .iter()
            .chain(&command.stdin)
            .cloned()
            .chain(command.acp.iter().map(|o| json!(o.prompt).to_string()))
            .any(|a| a.contains(&image) || a.contains(quoted));
        assert!(told, "{harness:?} kennt den Pfad nicht");
        match harness {
            HarnessKind::Claude => {
                let line: Value = serde_json::from_str(command.stdin.as_ref().unwrap()).unwrap();
                let content = &line["message"]["content"];
                assert_eq!(content[0]["source"]["media_type"], "image/png");
                assert_eq!(content[0]["source"]["data"], "iVBORw0KGgpyZXN0");
                assert_eq!(content.as_array().unwrap().len(), 2);
                assert_eq!(after(args, "--add-dir"), [&folder]);
                assert_eq!(after(args, "--input-format"), ["stream-json"]);
            }
            HarnessKind::Codex => {
                assert_eq!(after(args, "--image"), [&image]);
                let at = |x: &str| args.iter().position(|a| a == x).unwrap();
                assert!(at("--image") < at("--"));
            }
            HarnessKind::OpenCode => {
                let files = after(args, "--file");
                assert_eq!(files.len(), 3);
                assert_eq!(files[0], image);
            }
            HarnessKind::Kimi => assert_eq!(after(args, "--add-dir"), [&folder]),
            HarnessKind::Gemini => assert_eq!(after(args, "--include-directories"), [&folder]),
            HarnessKind::Antigravity => assert_eq!(after(args, "--add-dir"), [&folder]),
            HarnessKind::Qwen => {
                assert_eq!(after(args, "--add-dir"), [&folder]);
                if cfg!(unix) {
                    assert!(args[1].contains(r"App\ Daten/a/bild.png"), "{}", args[1]);
                    assert!(args[1].contains(r"App\ Daten/a/plan.pdf"));
                }
            }
        }
    }
}

#[test]
fn blinde_modelle_und_folgeauftraege_bekommen_kein_bild() {
    let dir = tempfile::tempdir().unwrap();
    for (blind, shown) in [(true, false), (false, true)] {
        for harness in HarnessKind::ALL {
            let mut request = order(dir.path(), harness);
            request.attachments.blind = blind;
            request.attachments.shown = shown;
            let command = build_command(&request).unwrap();
            // Antigravity CLI bekommt jeden Auftrag über stdin, hier ohne Bild.
            let message = command.stdin.as_deref();
            assert_eq!(message.is_some(), harness == HarnessKind::Antigravity);
            assert!(!message.unwrap_or_default().contains("\"image\""));
            assert!(after(&command.args, "--image").is_empty());
            let image = |a: &&str| a.ends_with("bild.png");
            assert!(!after(&command.args, "--file").iter().any(image));
            assert!(!command.args[1].contains("\n@") || blind);
            // Der Ordner bleibt lesbar.
            assert_eq!(command.reads.len(), 1);
        }
    }
}

#[test]
fn verschwundenes_bild_ist_ein_fehler() {
    let dir = tempfile::tempdir().unwrap();
    let request = order(dir.path(), HarnessKind::Claude);
    fs::remove_file(&request.attachments.files[0].0).unwrap();
    let err = build_command(&request).unwrap_err();
    assert!(err.to_string().contains("bild.png"));
}

// ---------- Verlauf ----------

#[test]
fn verlauf_kennt_seine_anhaenge() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = HistoryStore::new(&dir.path().join("history"));
    let flows = FlowStore::new(&dir.path().join("flows"));
    assert!(sessions.attachment_sets().unwrap().is_empty());

    let mut record = SessionRecord::new("s1", "/p".into(), HarnessKind::Claude, 1);
    record.begin_turn("Baue", 1);
    record.attach(&chosen("a", &["bild.png"]));
    record.begin_turn("Weiter", 2);
    sessions.save(&record).unwrap();
    let loaded = sessions.load("s1").unwrap();
    assert_eq!(loaded, record);
    assert!(matches!(&loaded.entries[0], Entry::Task { files, .. } if files == &["bild.png"]));
    assert!(matches!(&loaded.entries[1], Entry::Task { files, .. } if files.is_empty()));
    assert_eq!(
        sessions.attachment_sets().unwrap(),
        HashSet::from(["a".to_string()])
    );

    let request: FlowRequest = serde_json::from_value(serde_json::json!({
        "harness": "claude", "workdir": "/p", "goal": "x", "autonomy": "careful",
        "attachments": { "set": "b", "files": ["x.png"] },
    }))
    .unwrap();
    let record = FlowRecord::new("f1", &request, "x", 1);
    assert_eq!(record.summary().attachments, request.attachments);
    flows.save(&record).unwrap();
    assert_eq!(
        flows.attachment_sets().unwrap(),
        HashSet::from(["b".to_string()])
    );

    // Im Zweifel gilt nichts als herrenlos.
    fs::write(dir.path().join("flows/kaputt.json"), "{").unwrap();
    assert!(flows.attachment_sets().is_err());
}
