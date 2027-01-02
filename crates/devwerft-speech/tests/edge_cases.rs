//! Offline-Grenzfälle für Sprachmodelle, Downloads, Audio, Diktat und Fehlerpfade.
//! Läuft ohne Mikrofon, ohne Internet und ohne echte Whisper-Modelle; lokale
//! Testserver binden ausschließlich an `127.0.0.1:0`.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_core::models::local::LocalError;
use devwerft_speech::{
    Dictation, Job, Language, MIN_RATE, Microphone, ModelFiles, Models, Open, RATE, Recognizer,
    SpeechError, SpeechModel, Tape, Whisper, resample,
};

const DATA: &[u8] = b"0123456789";
/// sha256 von `DATA`.
const SUM: &str = "84d89877f0d4041efb6bf91a16f0248f2fd573e6af05c19f96bedb9f882f7882";

/// Liest die HTTP-Anfragezeilen bis zur Leerzeile und gibt die erste Zeile zurück.
fn read_request_line(stream: &std::net::TcpStream) -> String {
    let mut lines = BufReader::new(stream).lines().map_while(Result::ok);
    let first = lines.next().unwrap_or_default();
    for line in lines {
        if line.is_empty() {
            break;
        }
    }
    first
}

/// Startet einen einfachen lokalen HTTP-Server auf `127.0.0.1:0`, der jede
/// Anfrage an `handler` übergibt und die Anzahl der Anfragen zählt.
fn serve_with(
    handler: impl Fn(&mut std::net::TcpStream, &str) + Send + Sync + 'static,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&hits);
    let handler = Arc::new(handler);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let line = read_request_line(&stream);
            seen.fetch_add(1, Ordering::Relaxed);
            handler(&mut stream, &line);
        }
    });
    (base, hits)
}

fn respond(stream: &mut std::net::TcpStream, status: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn speech_model(id: &str, url: &str, sha256: &str, size: u64) -> SpeechModel {
    SpeechModel {
        id: id.into(),
        url: url.into(),
        sha256: sha256.into(),
        size,
    }
}

/// Legt ein gültiges Haupt- und Hilfsmodell an.
fn ready_models(dir: &Path) -> Models {
    let create = |id: &str| {
        std::fs::write(dir.join(format!("{id}.bin")), DATA).unwrap();
        speech_model(id, "http://127.0.0.1:9/", SUM, DATA.len() as u64)
    };
    Models::new(dir.into(), vec![create("klein")], create("stimme"))
}

fn tone(rate: u32, seconds: usize) -> Vec<f32> {
    (0..rate as usize * seconds)
        .map(|i| 0.3 * (i as f32 * 0.05).sin())
        .collect()
}

/// Mikrofon-Attrappe, die sofort Werte auf das Band schreibt.
struct FakeMic {
    samples: Vec<f32>,
    rate: u32,
    channels: usize,
    mark_broken: bool,
}

impl FakeMic {
    fn ok(samples: Vec<f32>) -> Self {
        Self {
            samples,
            rate: 48_000,
            channels: 1,
            mark_broken: false,
        }
    }
}

impl Microphone for FakeMic {
    fn open(&self, tape: Arc<Tape>) -> Result<Open, SpeechError> {
        tape.set_rate(self.rate);
        if !self.samples.is_empty() {
            tape.push(self.samples.iter().copied(), self.channels);
        }
        if self.mark_broken {
            tape.mark_broken();
        }
        Ok(Open::default())
    }
}

/// Mikrofon-Attrappe, die beim Öffnen einen bestimmten Fehler zurückgibt.
struct FailingMic(SpeechError);

impl Microphone for FailingMic {
    fn open(&self, _: Arc<Tape>) -> Result<Open, SpeechError> {
        Err(self.0.clone())
    }
}

/// Erkenner-Attrappe mit vorbestimmtem Ergebnis.
struct FixedRecognizer(Result<String, SpeechError>);

impl Recognizer for FixedRecognizer {
    fn recognize(
        &self,
        _: &ModelFiles,
        _: &[f32],
        _: Language,
        _: &Job,
    ) -> Result<String, SpeechError> {
        self.0.clone()
    }
}

/// Erkenner-Attrappe, die nach dem Abbruch absichtlich einen anderen Fehler liefert.
struct ErrorAfterStop(Mutex<Sender<()>>);

impl Recognizer for ErrorAfterStop {
    fn recognize(
        &self,
        _: &ModelFiles,
        _: &[f32],
        _: Language,
        job: &Job,
    ) -> Result<String, SpeechError> {
        self.0.lock().unwrap().send(()).unwrap();
        while !job.stopped() {
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(SpeechError::Recognition("zu spät".into()))
    }
}

// ---------- Modelle: beschädigte Dateien, Pfade, Auswahl ----------

#[test]
fn leere_abgeschnittene_und_zu_grosse_modelldateien_gelten_als_fehlend() {
    let cases: &[(&[u8], &[u8], &str)] = &[
        (b"", DATA, "leeres Hauptmodell"),
        (&DATA[..4], DATA, "abgeschnittenes Hauptmodell"),
        (b"0123456789EXTRA", DATA, "zu grosses Hauptmodell"),
        (DATA, b"", "leeres Hilfsmodell"),
        (DATA, &DATA[..3], "abgeschnittenes Hilfsmodell"),
        (DATA, b"0123456789EXTRA", "zu grosses Hilfsmodell"),
    ];
    for (main_bytes, voice_bytes, label) in cases {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("klein.bin"), main_bytes).unwrap();
        std::fs::write(dir.path().join("stimme.bin"), voice_bytes).unwrap();
        let models = Models::new(
            dir.path().into(),
            vec![speech_model(
                "klein",
                "http://127.0.0.1:9/",
                SUM,
                DATA.len() as u64,
            )],
            speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
        );
        assert!(!models.installed("klein"), "{label}");
        assert_eq!(models.chosen(), None, "{label}");
        assert_eq!(models.choose("klein"), Err(SpeechError::NoModel), "{label}");
    }
}

#[test]
fn verzeichnis_oder_nullgroesse_gilt_nicht_als_installiert() {
    // Verzeichnis mit passender Metadaten-Größe darf nicht als Modell zählen.
    let dir = tempfile::tempdir().unwrap();
    let fake_model_dir = dir.path().join("klein.bin");
    std::fs::create_dir(&fake_model_dir).unwrap();
    let dir_len = fake_model_dir.metadata().unwrap().len();
    std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
    let models = Models::new(
        dir.path().into(),
        vec![speech_model("klein", "http://127.0.0.1:9/", SUM, dir_len)],
        speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
    );
    assert!(!models.installed("klein"));
    assert_eq!(models.chosen(), None);
    assert_eq!(models.choose("klein"), Err(SpeechError::NoModel));

    // Fehlende Datei bei erwarteter Größe 0 darf nicht als installiert gelten.
    let missing_dir = tempfile::tempdir().unwrap();
    std::fs::write(missing_dir.path().join("stimme.bin"), b"").unwrap();
    let zero_models = Models::new(
        missing_dir.path().into(),
        vec![speech_model("klein", "http://127.0.0.1:9/", "", 0)],
        speech_model("stimme", "http://127.0.0.1:9/", "", 0),
    );
    assert!(!zero_models.installed("klein"));
    assert_eq!(zero_models.chosen(), None);
}

#[test]
fn beschaedigte_speech_json_faellt_auf_installiertes_modell_zurueck() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("klein.bin"), DATA).unwrap();
    std::fs::write(dir.path().join("gross.bin"), DATA).unwrap();
    std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
    let models = Models::new(
        dir.path().into(),
        vec![
            speech_model("klein", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
            speech_model("gross", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
        ],
        speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
    );
    let settings = dir.path().join("speech.json");
    for broken in [
        "",
        "{",
        "null",
        r#"{"model": 42}"#,
        r#"{"model": "unbekannt"}"#,
        r#"{"model": null}"#,
    ] {
        std::fs::write(&settings, broken).unwrap();
        assert_eq!(models.chosen().as_deref(), Some("klein"), "{broken}");
    }

    // Auch ein Verzeichnis namens speech.json blockiert den Zugriff nicht.
    std::fs::remove_file(&settings).unwrap();
    std::fs::create_dir(&settings).unwrap();
    assert_eq!(models.chosen().as_deref(), Some("klein"));

    // Wird das erstgenannte Modell beschädigt, übernimmt das zweite.
    std::fs::write(dir.path().join("klein.bin"), b"kaputt").unwrap();
    assert_eq!(models.chosen().as_deref(), Some("gross"));
}

#[test]
fn install_prueft_unbekanntes_modell_datei_als_ordner_und_platzmangel() {
    let dir = tempfile::tempdir().unwrap();
    let models = Models::new(
        dir.path().into(),
        vec![speech_model(
            "klein",
            "http://127.0.0.1:9/",
            SUM,
            DATA.len() as u64,
        )],
        speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
    );
    assert_eq!(
        models.install("unbekannt", &Arc::default(), &mut |_| {}),
        Err(SpeechError::UnknownModel)
    );

    // Ein reguläres File als Wurzelordner führt sauber zu einem Dateifehler.
    let file_as_root = dir.path().join("keine-ordner");
    std::fs::write(&file_as_root, b"x").unwrap();
    let blocked = Models::new(
        file_as_root,
        vec![speech_model(
            "klein",
            "http://127.0.0.1:9/",
            SUM,
            DATA.len() as u64,
        )],
        speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
    );
    assert!(matches!(
        blocked.install("klein", &Arc::default(), &mut |_| {}),
        Err(SpeechError::Io(_))
    ));
    assert_eq!(blocked.choose("klein"), Err(SpeechError::NoModel));

    // Extrem große Modellgröße (u64::MAX) darf keinen Integer-Überlauf auslösen.
    let huge = Models::new(
        dir.path().join("huge"),
        vec![speech_model("klein", "http://127.0.0.1:9/", SUM, u64::MAX)],
        speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
    );
    let result = huge.install("klein", &Arc::default(), &mut |_| {});
    assert_eq!(result, Err(SpeechError::NoSpace));
}

#[test]
fn remove_loescht_part_datei_ist_idempotent_und_schont_hilfsmodell() {
    let dir = tempfile::tempdir().unwrap();
    let models = Models::new(
        dir.path().into(),
        vec![speech_model(
            "klein",
            "http://127.0.0.1:9/",
            SUM,
            DATA.len() as u64,
        )],
        speech_model("stimme", "http://127.0.0.1:9/", SUM, DATA.len() as u64),
    );
    std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
    std::fs::write(dir.path().join("klein.part"), &DATA[..5]).unwrap();

    models.remove("klein").unwrap();
    assert!(!dir.path().join("klein.part").exists());
    assert!(dir.path().join("stimme.bin").exists());
    // Zweites Löschen ohne Dateien bleibt fehlerfrei.
    models.remove("klein").unwrap();
    assert_eq!(models.remove("fremd"), Err(SpeechError::UnknownModel));
}

#[test]
fn speech_model_serialisiert_keine_internen_felder() {
    let model = speech_model("klein", "https://example.invalid/m.bin", SUM, 123);
    let value = serde_json::to_value(&model).unwrap();
    let object = value.as_object().unwrap();
    assert_eq!(object.get("id").and_then(|v| v.as_str()), Some("klein"));
    assert_eq!(object.get("size").and_then(|v| v.as_u64()), Some(123));
    assert!(!object.contains_key("url"));
    assert!(!object.contains_key("sha256"));
}

// ---------- Downloads: HTTP-Fehler, Abbruch, kaputte .part-Dateien ----------

#[test]
fn http_404_und_500_brechen_sofort_als_netzwerkfehler_ab() {
    for (status, expected) in [
        ("404 Not Found", "404"),
        ("500 Internal Server Error", "500"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
        let status_owned = status.to_string();
        let (base, hits) = serve_with(move |stream, _| {
            respond(stream, &status_owned, b"fehler");
        });
        let url = format!("{base}/klein.bin");
        let models = Models::new(
            dir.path().into(),
            vec![speech_model("klein", &url, SUM, DATA.len() as u64)],
            speech_model("stimme", &url, SUM, DATA.len() as u64),
        );
        let err = models
            .install("klein", &Arc::default(), &mut |_| {})
            .unwrap_err();
        assert!(
            matches!(&err, SpeechError::Network(detail) if detail.contains(expected)),
            "unerwarteter Fehler: {err:?}"
        );
        assert_eq!(
            hits.load(Ordering::Relaxed),
            1,
            "HTTP {expected} wird nicht wiederholt"
        );
        assert!(!models.installed("klein"));
        assert!(!dir.path().join("klein.bin").exists());
    }
}

#[test]
fn abbruch_bei_hilfsmodell_laesst_hauptmodell_unangetastet() {
    let dir = tempfile::tempdir().unwrap();
    let (base, hits) = serve_with(|stream, line| {
        if line.contains("/stimme.bin") {
            respond(stream, "500 Internal Server Error", b"boom");
        } else {
            respond(stream, "200 OK", DATA);
        }
    });
    let models = Models::new(
        dir.path().into(),
        vec![speech_model(
            "klein",
            &format!("{base}/klein.bin"),
            SUM,
            DATA.len() as u64,
        )],
        speech_model(
            "stimme",
            &format!("{base}/stimme.bin"),
            SUM,
            DATA.len() as u64,
        ),
    );
    let err = models
        .install("klein", &Arc::default(), &mut |_| {})
        .unwrap_err();
    assert!(matches!(&err, SpeechError::Network(detail) if detail.contains("500")));
    assert_eq!(hits.load(Ordering::Relaxed), 1);
    assert!(!dir.path().join("stimme.bin").exists());
    assert!(!dir.path().join("klein.bin").exists());
}

#[test]
fn abgeschnittene_200_antwort_ersetzt_alte_part_datei_und_meldet_netzwerkfehler() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
    std::fs::write(dir.path().join("klein.part"), b"ALT").unwrap();
    let (base, _) = serve_with(|stream, _| {
        respond(stream, "200 OK", &DATA[..4]);
    });
    let url = format!("{base}/klein.bin");
    let models = Models::new(
        dir.path().into(),
        vec![speech_model("klein", &url, SUM, DATA.len() as u64)],
        speech_model("stimme", &url, SUM, DATA.len() as u64),
    );
    let err = models
        .install("klein", &Arc::default(), &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, SpeechError::Network(_)), "{err:?}");
    assert!(!models.installed("klein"));
    assert!(!dir.path().join("klein.bin").exists());
    assert_eq!(
        std::fs::read(dir.path().join("klein.part")).unwrap(),
        &DATA[..4]
    );
}

#[test]
fn server_ohne_range_ersetzt_beschaedigte_part_datei() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
    std::fs::write(dir.path().join("klein.part"), b"MUEL").unwrap();
    let (base, _) = serve_with(|stream, _| {
        respond(stream, "200 OK", DATA);
    });
    let url = format!("{base}/klein.bin");
    let models = Models::new(
        dir.path().into(),
        vec![speech_model("klein", &url, SUM, DATA.len() as u64)],
        speech_model("stimme", &url, SUM, DATA.len() as u64),
    );
    models
        .install("klein", &Arc::default(), &mut |_| {})
        .unwrap();
    assert_eq!(std::fs::read(dir.path().join("klein.bin")).unwrap(), DATA);
    assert!(!dir.path().join("klein.part").exists());
}

#[test]
fn uebergrosse_oder_beschaedigte_part_datei_wird_bei_416_verworfen() {
    for bad in [b"XXXXXXXXXX".as_slice(), b"0123456789EXTRA".as_slice()] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
        std::fs::write(dir.path().join("klein.part"), bad).unwrap();
        let (base, _) = serve_with(|stream, _| {
            respond(stream, "416 Range Not Satisfiable", b"");
        });
        let url = format!("{base}/klein.bin");
        let models = Models::new(
            dir.path().into(),
            vec![speech_model("klein", &url, SUM, DATA.len() as u64)],
            speech_model("stimme", &url, SUM, DATA.len() as u64),
        );
        let result = models.install("klein", &Arc::default(), &mut |_| {});
        assert_eq!(result, Err(SpeechError::Checksum));
        assert!(!dir.path().join("klein.part").exists());
        assert!(!dir.path().join("klein.bin").exists());
    }
}

#[test]
fn abbruch_waehrend_des_downloads_haelt_sauber_an() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("stimme.bin"), DATA).unwrap();
    let payload: Vec<u8> = vec![b'a'; 64 * 1024];
    let payload_len = payload.len() as u64;
    let payload_for_server = payload;
    let (base, _) = serve_with(move |stream, _| {
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload_for_server.len() - 1,
            payload_for_server.len(),
            payload_for_server.len()
        );
        let _ = stream.write_all(head.as_bytes());
        for chunk in payload_for_server.chunks(8 * 1024) {
            if stream.write_all(chunk).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let url = format!("{base}/klein.bin");
    let models = Models::new(
        dir.path().into(),
        vec![speech_model("klein", &url, "unwichtig", payload_len)],
        speech_model("stimme", &url, SUM, DATA.len() as u64),
    );
    let stop = Arc::new(AtomicBool::new(false));
    let mut progress_calls = 0usize;
    let result = models.install("klein", &stop, &mut |_| {
        progress_calls += 1;
        stop.store(true, Ordering::Relaxed);
    });
    assert_eq!(result, Err(SpeechError::Stopped));
    assert!(progress_calls >= 1);
    assert!(!models.installed("klein"));
    assert!(!dir.path().join("klein.bin").exists());
}

// ---------- Diktat, Audio, Whisper und Fehlercodes ----------

#[test]
fn geloeschtes_modell_und_erkennungsfehler_werden_sauber_beendet() {
    // Modell wird zwischen start() und finish() gelöscht.
    let dir = tempfile::tempdir().unwrap();
    let models = ready_models(dir.path());
    let dictation = Dictation::new(
        Box::new(FakeMic::ok(tone(48_000, 1))),
        Box::new(FixedRecognizer(Ok("Hallo".into()))),
    );
    let id = dictation.start(&models).unwrap();
    models.remove("klein").unwrap();
    assert_eq!(
        dictation.finish(id, &models, Language::De),
        Err(SpeechError::NoModel)
    );
    assert_eq!(dictation.progress(id), Err(SpeechError::Gone));
    assert_eq!(
        dictation.finish(id, &models, Language::De),
        Err(SpeechError::Gone)
    );

    // Fehler aus dem Recognizer räumen den Zustand ebenfalls vollständig auf.
    let models = ready_models(dir.path());
    for err in [
        SpeechError::Recognition("defekt".into()),
        SpeechError::Unsupported,
    ] {
        let dictation = Dictation::new(
            Box::new(FakeMic::ok(tone(48_000, 1))),
            Box::new(FixedRecognizer(Err(err.clone()))),
        );
        let id = dictation.start(&models).unwrap();
        assert_eq!(dictation.finish(id, &models, Language::En), Err(err));
        assert_eq!(dictation.progress(id), Err(SpeechError::Gone));
    }
}

#[test]
fn abbruch_waehrend_umwandlung_ueberschreibt_spaeten_erkennungsfehler() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready_models(dir.path());
    let (started, running): (_, Receiver<()>) = channel();
    let dictation = Dictation::new(
        Box::new(FakeMic::ok(tone(48_000, 1))),
        Box::new(ErrorAfterStop(Mutex::new(started))),
    );
    let id = dictation.start(&models).unwrap();
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| dictation.finish(id, &models, Language::De));
        running.recv().unwrap();
        // Eine fremde ID bricht die laufende Umwandlung nicht ab.
        dictation.cancel(id + 99);
        assert!(dictation.progress(id).is_ok());
        dictation.cancel(id);
        assert_eq!(handle.join().unwrap(), Err(SpeechError::Stopped));
    });
    assert_eq!(dictation.progress(id), Err(SpeechError::Gone));
}

#[test]
fn neues_diktat_waehrend_umwandlung_haelt_altes_an_und_schuetzt_neues() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready_models(dir.path());
    let (started, running): (_, Receiver<()>) = channel();
    let dictation = Dictation::new(
        Box::new(FakeMic::ok(tone(48_000, 1))),
        Box::new(ErrorAfterStop(Mutex::new(started))),
    );
    let first = dictation.start(&models).unwrap();
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| dictation.finish(first, &models, Language::De));
        running.recv().unwrap();
        let second = dictation.start(&models).unwrap();
        assert_eq!(handle.join().unwrap(), Err(SpeechError::Stopped));
        // Das neue Diktat bleibt unberührt aktiv.
        assert_eq!(dictation.progress(second).unwrap().percent, None);
        dictation.cancel(second);
        assert_eq!(dictation.progress(second), Err(SpeechError::Gone));
    });
}

#[test]
fn mikrofon_fehler_stumm_leer_nan_und_abgebrochen_zustande() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready_models(dir.path());

    for err in [
        SpeechError::NoMicrophone,
        SpeechError::Microphone("belegt".into()),
    ] {
        let dictation = Dictation::new(
            Box::new(FailingMic(err.clone())),
            Box::new(FixedRecognizer(Ok("x".into()))),
        );
        assert_eq!(dictation.start(&models), Err(err));
    }

    // Leere Aufnahme und NaN-Werte gelten als stumm.
    for samples in [vec![], vec![f32::NAN; 1024]] {
        let dictation = Dictation::new(
            Box::new(FakeMic::ok(samples)),
            Box::new(FixedRecognizer(Ok("erfunden".into()))),
        );
        let id = dictation.start(&models).unwrap();
        assert_eq!(
            dictation.finish(id, &models, Language::De),
            Err(SpeechError::Mute)
        );
    }

    // Abgebrochenes Mikrofon meldet ended = true; Lautstärke bleibt auf <= 1.0 begrenzt.
    let dictation = Dictation::new(
        Box::new(FakeMic {
            samples: vec![2.5; 48_000],
            rate: 48_000,
            channels: 1,
            mark_broken: true,
        }),
        Box::new(FixedRecognizer(Ok("  Text\tmit\nZeilen  ".into()))),
    );
    let id = dictation.start(&models).unwrap();
    let progress = dictation.progress(id).unwrap();
    assert!(progress.ended);
    assert!(progress.level <= 1.0);
    assert_eq!(
        dictation.finish(id, &models, Language::De).unwrap(),
        "Text mit Zeilen"
    );
}

#[test]
fn bereinigt_abspann_behaelt_aber_lange_und_echte_saetze() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready_models(dir.path());
    for credit in [
        "Thanks for watching!",
        "Subtitles by Example",
        "Untertitel im Auftrag des ZDF",
        "Vielen Dank fürs Zusehen.",
        "Copyright WDR 2026",
    ] {
        let dictation = Dictation::new(
            Box::new(FakeMic::ok(tone(48_000, 1))),
            Box::new(FixedRecognizer(Ok(credit.into()))),
        );
        let id = dictation.start(&models).unwrap();
        assert_eq!(
            dictation.finish(id, &models, Language::En),
            Err(SpeechError::Nothing),
            "{credit}"
        );
    }

    // Ab 90 Zeichen wird ein Satz nicht mehr als Abspann verworfen.
    let long_sentence =
        "Untertitel von einem kurzen Erklärvideo sollen sauber formatiert im Projektordner landen.";
    assert!(long_sentence.len() >= 90);
    let dictation = Dictation::new(
        Box::new(FakeMic::ok(tone(48_000, 1))),
        Box::new(FixedRecognizer(Ok(long_sentence.into()))),
    );
    let id = dictation.start(&models).unwrap();
    assert_eq!(
        dictation.finish(id, &models, Language::De).unwrap(),
        long_sentence
    );
}

#[test]
fn audio_grenzfaelle_und_resampling_ohne_panik() {
    let tape = Tape::new(0);
    tape.set_rate(0);
    tape.push([0.5, 0.5, 0.5].into_iter(), 0);
    assert!(tape.ended());
    assert_eq!(tape.take(), (vec![], MIN_RATE));

    // Ungerade Sample-Anzahl bei Stereo lässt den einzelnen Rest sauber fallen.
    let stereo = Tape::new(1);
    stereo.set_rate(4);
    stereo.push([1.0, 0.0, 0.5].into_iter(), 2);
    assert_eq!(stereo.take(), (vec![0.5], MIN_RATE));

    assert_eq!(resample(&[0.25, -0.25], 0), vec![0.25, -0.25]);
    assert_eq!(resample(&[0.25, -0.25], RATE), vec![0.25, -0.25]);
    assert!(resample(&[], 48_000).is_empty());

    let job = Job::default();
    job.set_percent(250);
    assert_eq!(job.percent(), 100);
}

#[test]
fn whisper_lehnt_fehlende_oder_beschaedigte_dateien_sauber_ab() {
    let dir = tempfile::tempdir().unwrap();
    let samples = tone(RATE, 1);
    let missing = ModelFiles {
        speech: dir.path().join("fehlt-speech.bin"),
        voice: dir.path().join("fehlt-voice.bin"),
    };
    let empty_speech = dir.path().join("leer-speech.bin");
    let empty_voice = dir.path().join("leer-voice.bin");
    std::fs::write(&empty_speech, b"").unwrap();
    std::fs::write(&empty_voice, b"").unwrap();
    let garbage_speech = dir.path().join("muell-speech.bin");
    let garbage_voice = dir.path().join("muell-voice.bin");
    std::fs::write(&garbage_speech, b"kein-ggml-modell").unwrap();
    std::fs::write(&garbage_voice, b"kein-silero-modell").unwrap();

    for files in [
        missing,
        ModelFiles {
            speech: empty_speech,
            voice: empty_voice,
        },
        ModelFiles {
            speech: garbage_speech,
            voice: garbage_voice,
        },
    ] {
        let result = Whisper.recognize(&files, &samples, Language::De, &Job::default());
        if devwerft_speech::supported() {
            assert!(
                matches!(result, Err(SpeechError::Recognition(_))),
                "{result:?}"
            );
        } else {
            assert_eq!(result, Err(SpeechError::Unsupported));
        }
    }
}

#[test]
fn alle_fehlercodes_und_konvertierungen_sind_konsistent() {
    let errors = [
        (SpeechError::Unsupported, "unsupported"),
        (SpeechError::UnknownModel, "unknown_model"),
        (SpeechError::NoModel, "no_model"),
        (SpeechError::Busy, "busy"),
        (SpeechError::NoMicrophone, "no_microphone"),
        (SpeechError::Denied, "denied"),
        (SpeechError::Microphone("x".into()), "microphone"),
        (SpeechError::Mute, "mute"),
        (SpeechError::Nothing, "nothing"),
        (SpeechError::Gone, "gone"),
        (SpeechError::Stopped, "stopped"),
        (SpeechError::NoSpace, "no_space"),
        (SpeechError::Checksum, "checksum"),
        (SpeechError::Network("x".into()), "network"),
        (SpeechError::Recognition("x".into()), "recognition"),
        (SpeechError::Io("x".into()), "io"),
    ];
    for (err, code) in &errors {
        assert_eq!(err.code(), *code);
        assert_eq!(err.to_wire(), format!("[{code}] {err}"));
    }

    assert_eq!(
        SpeechError::from(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "verweigert"
        ))
        .code(),
        "io"
    );
    assert_eq!(SpeechError::from(LocalError::Stopped), SpeechError::Stopped);
    assert_eq!(
        SpeechError::from(LocalError::Checksum),
        SpeechError::Checksum
    );
    assert_eq!(
        SpeechError::from(LocalError::NoSpace(1024)),
        SpeechError::NoSpace
    );
    assert_eq!(
        SpeechError::from(LocalError::Network("weg".into())),
        SpeechError::Network("weg".into())
    );
    assert_eq!(
        SpeechError::from(LocalError::Http("127.0.0.1".into(), 404)),
        SpeechError::Network("127.0.0.1: 404".into())
    );
    assert_eq!(
        SpeechError::from(LocalError::Io("disk".into())),
        SpeechError::Io("disk".into())
    );
    assert!(matches!(
        SpeechError::from(LocalError::Busy),
        SpeechError::Io(_)
    ));
}
