//! Diktieren mit nachgebautem Mikrofon und nachgebauter Erkennung.

use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_speech::{
    Dictation, Job, Language, Microphone, ModelFiles, Models, Open, Recognizer, SpeechError,
    SpeechModel, Tape,
};

/// Spielt sofort ab, was es bekommen hat, mit 48.000 Werten in zwei Kanälen.
struct Played(Vec<f32>);

impl Microphone for Played {
    fn open(&self, tape: Arc<Tape>) -> Result<Open, SpeechError> {
        tape.set_rate(48_000);
        let both: Vec<f32> = self.0.iter().flat_map(|s| [*s, *s]).collect();
        tape.push(both.into_iter(), 2);
        Ok(Open::default())
    }
}

struct Broken;

impl Microphone for Broken {
    fn open(&self, _: Arc<Tape>) -> Result<Open, SpeechError> {
        Err(SpeechError::Denied)
    }
}

/// Antwortet immer gleich und merkt sich, was es bekam.
struct Says(&'static str, Arc<Mutex<Vec<(usize, Language)>>>);

impl Recognizer for Says {
    fn recognize(
        &self,
        files: &ModelFiles,
        samples: &[f32],
        language: Language,
        _: &Job,
    ) -> Result<String, SpeechError> {
        assert!(files.speech.is_file() && files.voice.is_file());
        self.1.lock().unwrap().push((samples.len(), language));
        Ok(self.0.into())
    }
}

/// Rechnet, bis jemand anhält.
struct Endless(Mutex<Sender<()>>);

impl Recognizer for Endless {
    fn recognize(
        &self,
        _: &ModelFiles,
        _: &[f32],
        _: Language,
        job: &Job,
    ) -> Result<String, SpeechError> {
        job.set_percent(40);
        self.0.lock().unwrap().send(()).unwrap();
        while !job.stopped() {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok("zu spät".into())
    }
}

fn tone(seconds: usize) -> Vec<f32> {
    (0..48_000 * seconds)
        .map(|i| 0.3 * (i as f32 * 0.05).sin())
        .collect()
}

/// Ein Ordner mit einem schon geladenen Modell.
fn ready(dir: &Path) -> Models {
    let model = |id: &str| {
        std::fs::write(dir.join(format!("{id}.bin")), b"test").unwrap();
        SpeechModel {
            id: id.into(),
            url: "http://127.0.0.1:9/".into(),
            sha256: String::new(),
            size: 4,
        }
    };
    Models::new(dir.into(), vec![model("klein")], model("stimme"))
}

fn dictation(sound: Vec<f32>, answer: &'static str) -> Dictation {
    Dictation::new(
        Box::new(Played(sound)),
        Box::new(Says(answer, Arc::default())),
    )
}

#[test]
fn aus_sprache_wird_glatter_text_und_nichts_bleibt_liegen() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready(dir.path());
    let heard = Arc::default();
    let dictation = Dictation::new(
        Box::new(Played(tone(2))),
        Box::new(Says(" Baue eine Suche\n ein. ", Arc::clone(&heard))),
    );
    let id = dictation.start(&models).unwrap();
    let progress = dictation.progress(id).unwrap();
    assert_eq!(progress.seconds, 2.0);
    assert!(progress.level > 0.1 && !progress.ended);
    let text = dictation.finish(id, &models, Language::De).unwrap();
    assert_eq!(text, "Baue eine Suche ein.");
    assert_eq!(*heard.lock().unwrap(), [(32_000, Language::De)]);

    // Die Aufnahme lässt sich kein zweites Mal holen und steht in keiner Datei.
    assert_eq!(dictation.progress(id), Err(SpeechError::Gone));
    assert_eq!(
        dictation.finish(id, &models, Language::De),
        Err(SpeechError::Gone)
    );
    let mut files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    files.sort();
    assert_eq!(files, ["klein.bin", "stimme.bin"]);
}

#[test]
fn stille_ergibt_keinen_erfundenen_text() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready(dir.path());
    for (sound, answer, error) in [
        (vec![0.0; 48_000], "Vielen Dank.", SpeechError::Mute),
        (vec![0.0004; 48_000], "Vielen Dank.", SpeechError::Nothing),
        (tone(1), " ... ", SpeechError::Nothing),
        (tone(1), "", SpeechError::Nothing),
        (tone(1), "Untertitelung des ZDF, 2020", SpeechError::Nothing),
    ] {
        let dictation = dictation(sound, answer);
        let id = dictation.start(&models).unwrap();
        assert_eq!(
            dictation.finish(id, &models, Language::De),
            Err(error),
            "{answer}"
        );
    }
    // Wer wirklich über Untertitel spricht, behält seinen Satz.
    let wish = "Untertitel sollen unter dem Video stehen.";
    let dictation = dictation(tone(1), wish);
    let id = dictation.start(&models).unwrap();
    assert_eq!(dictation.finish(id, &models, Language::De).unwrap(), wish);
}

#[test]
fn ohne_modell_oder_erlaubnis_beginnt_nichts() {
    let dir = tempfile::tempdir().unwrap();
    let empty = Models::new(
        dir.path().into(),
        devwerft_speech::catalog(),
        devwerft_speech::voice(),
    );
    assert_eq!(
        dictation(tone(1), "x").start(&empty),
        Err(SpeechError::NoModel)
    );
    let denied = Dictation::new(Box::new(Broken), Box::new(Says("x", Arc::default())));
    assert_eq!(denied.start(&ready(dir.path())), Err(SpeechError::Denied));
}

#[test]
fn ein_neues_diktat_verwirft_das_alte() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready(dir.path());
    let dictation = dictation(tone(1), "Hallo");
    let first = dictation.start(&models).unwrap();
    let second = dictation.start(&models).unwrap();
    assert_eq!(dictation.progress(first), Err(SpeechError::Gone));
    // Das alte Feld kann das neue Diktat nicht abbrechen.
    dictation.cancel(first);
    assert!(dictation.progress(second).is_ok());
    dictation.cancel_all();
    assert_eq!(dictation.progress(second), Err(SpeechError::Gone));
}

#[test]
fn nach_der_hoechstdauer_kommt_nichts_mehr_dazu() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready(dir.path());
    let dictation = dictation(tone(3), "Hallo").with_limit(2);
    let id = dictation.start(&models).unwrap();
    let progress = dictation.progress(id).unwrap();
    assert!(progress.ended);
    assert_eq!(progress.seconds, 2.0);
    assert_eq!(
        dictation.finish(id, &models, Language::En).unwrap(),
        "Hallo"
    );
}

#[test]
fn umwandeln_laesst_sich_abbrechen() {
    let dir = tempfile::tempdir().unwrap();
    let models = ready(dir.path());
    let (started, running): (_, Receiver<()>) = channel();
    let dictation = Dictation::new(
        Box::new(Played(tone(1))),
        Box::new(Endless(Mutex::new(started))),
    );
    let id = dictation.start(&models).unwrap();
    std::thread::scope(|scope| {
        let result = scope.spawn(|| dictation.finish(id, &models, Language::De));
        running.recv().unwrap();
        let progress = dictation.progress(id).unwrap();
        assert_eq!(progress.percent, Some(40));
        dictation.cancel(id);
        assert_eq!(result.join().unwrap(), Err(SpeechError::Stopped));
    });
}

#[test]
fn oeffnen_des_mikrofons_blockiert_keinen_abbruch() {
    struct BlockingMic {
        entered: Mutex<Sender<()>>,
        release: Mutex<Receiver<()>>,
    }
    impl Microphone for BlockingMic {
        fn open(&self, _: Arc<Tape>) -> Result<Open, SpeechError> {
            self.entered.lock().unwrap().send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            Ok(Open::default())
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let models = ready(dir.path());
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    let dictation = Dictation::new(
        Box::new(BlockingMic {
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
        }),
        Box::new(Says("Hallo", Arc::default())),
    );
    std::thread::scope(|scope| {
        let starting = scope.spawn(|| dictation.start(&models));
        entered_rx.recv().unwrap();
        // Muss sofort durchlaufen, obwohl open() noch blockiert.
        dictation.cancel_all();
        release_tx.send(()).unwrap();
        assert_eq!(starting.join().unwrap(), Err(SpeechError::Gone));
    });
}
