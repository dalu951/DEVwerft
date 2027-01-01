//! Ein Diktat: aufnehmen, anhalten, umwandeln. Es gibt immer nur eins.

use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;

use crate::audio::{Heard, Tape, heard, resample};
use crate::error::SpeechError;
use crate::microphone::{Microphone, Open};
use crate::model::Models;
use crate::recognizer::{Job, Language, Recognizer};

/// Länger als fünf Minuten am Stück diktiert kaum jemand einen Auftrag.
pub const LIMIT_SECONDS: u32 = 300;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub seconds: f32,
    /// Lautstärke von 0 bis 1.
    pub level: f32,
    /// Es kommt nichts mehr dazu: Zeit abgelaufen oder Mikrofon weg.
    pub ended: bool,
    /// Wie weit das Umwandeln ist, `None`: Es wird noch aufgenommen.
    pub percent: Option<u32>,
}

enum Stage {
    Starting,
    Recording { tape: Arc<Tape>, open: Open },
    Converting { job: Arc<Job> },
}

pub struct Dictation {
    microphone: Box<dyn Microphone>,
    recognizer: Box<dyn Recognizer>,
    limit: u32,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    last: u64,
    current: Option<(u64, Stage)>,
}

impl Dictation {
    pub fn new(microphone: Box<dyn Microphone>, recognizer: Box<dyn Recognizer>) -> Self {
        Self {
            microphone,
            recognizer,
            limit: LIMIT_SECONDS,
            state: Mutex::default(),
        }
    }

    pub fn with_limit(mut self, seconds: u32) -> Self {
        self.limit = seconds;
        self
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Öffnet das Mikrofon. Ein älteres Diktat wird verworfen: Sein Feld gibt es
    /// vielleicht gar nicht mehr.
    pub fn start(&self, models: &Models) -> Result<u64, SpeechError> {
        models.files()?;
        let (id, previous) = {
            let mut state = self.lock();
            state.last += 1;
            let id = state.last;
            let previous = take_discard(&mut state);
            state.current = Some((id, Stage::Starting));
            (id, previous)
        };
        // Das alte Mikrofon außerhalb der Sperre schließen.
        drop(previous);
        let tape = Arc::new(Tape::new(self.limit));
        let open = match self.microphone.open(Arc::clone(&tape)) {
            Ok(open) => open,
            Err(err) => {
                self.lock().current.take_if(|(current, _)| *current == id);
                return Err(err);
            }
        };
        let stale = {
            let mut state = self.lock();
            if matches!(state.current, Some((current, Stage::Starting)) if current == id) {
                state.current = Some((id, Stage::Recording { tape, open }));
                None
            } else {
                Some(open)
            }
        };
        if let Some(open) = stale {
            drop(open);
            return Err(SpeechError::Gone);
        }
        Ok(id)
    }

    pub fn progress(&self, id: u64) -> Result<Progress, SpeechError> {
        match &self.lock().current {
            Some((current, Stage::Recording { tape, .. })) if *current == id => Ok(Progress {
                seconds: tape.seconds(),
                level: tape.level().min(1.0),
                ended: tape.ended(),
                percent: None,
            }),
            Some((current, Stage::Converting { job })) if *current == id => Ok(Progress {
                seconds: 0.0,
                level: 0.0,
                ended: true,
                percent: Some(job.percent()),
            }),
            _ => Err(SpeechError::Gone),
        }
    }

    /// Schließt das Mikrofon und wandelt um. Die Aufnahme endet hier in jedem Fall.
    pub fn finish(
        &self,
        id: u64,
        models: &Models,
        language: Language,
    ) -> Result<String, SpeechError> {
        let job = Arc::new(Job::default());
        let (tape, open) = {
            let mut state = self.lock();
            match state.current.take() {
                Some((current, Stage::Recording { tape, open })) if current == id => {
                    let job = Arc::clone(&job);
                    state.current = Some((id, Stage::Converting { job }));
                    (tape, open)
                }
                other => {
                    state.current = other;
                    return Err(SpeechError::Gone);
                }
            }
        };
        // Das Mikrofon außerhalb der Sperre schließen, damit Fortschritt und
        // Abbruch nicht auf den Audio-Thread warten müssen.
        drop(open);
        let result = if job.stopped() {
            Err(SpeechError::Stopped)
        } else {
            self.convert(&tape, models, language, &job)
        };
        let mut state = self.lock();
        state.current.take_if(|(current, _)| *current == id);
        // Wer im letzten Moment abbricht, will keinen Text mehr.
        if job.stopped() {
            return Err(SpeechError::Stopped);
        }
        result
    }

    fn convert(
        &self,
        tape: &Tape,
        models: &Models,
        language: Language,
        job: &Job,
    ) -> Result<String, SpeechError> {
        let (samples, rate) = tape.take();
        match heard(&samples, rate) {
            Heard::Dead => return Err(SpeechError::Mute),
            Heard::Quiet => return Err(SpeechError::Nothing),
            Heard::Something => {}
        }
        let samples = resample(&samples, rate);
        let files = models.files()?;
        let text = self.recognizer.recognize(&files, &samples, language, job)?;
        tidy(&text).ok_or(SpeechError::Nothing)
    }

    /// Verwirft die Aufnahme oder hält das Umwandeln an.
    pub fn cancel(&self, id: u64) {
        let previous = {
            let mut state = self.lock();
            let previous = state.current.take_if(|(current, _)| *current == id);
            if let Some((_, Stage::Converting { job })) = &previous {
                job.stop();
            }
            previous
        };
        drop(previous);
    }

    /// Verwirft, was gerade läuft, etwa wenn sich das Fenster schließt.
    pub fn cancel_all(&self) {
        let previous = {
            let mut state = self.lock();
            take_discard(&mut state)
        };
        drop(previous);
    }
}

fn take_discard(state: &mut State) -> Option<(u64, Stage)> {
    let previous = state.current.take();
    if let Some((_, Stage::Converting { job })) = &previous {
        job.stop();
    }
    previous
}

/// Glättet Leerzeichen. `None`, wenn nichts Gesprochenes übrig bleibt: Aus
/// Rauschen macht Whisper gern den Abspann, mit dem es gelernt hat.
fn tidy(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let small = text.to_lowercase();
    let credits = [
        "untertitel im auftrag",
        "untertitel von",
        "untertitel der",
        "untertitelung",
        "subtitles by",
        "copyright wdr",
        "vielen dank fürs zusehen",
        "danke fürs zusehen",
        "thanks for watching",
    ];
    let is_credit = text.len() < 90 && credits.iter().any(|c| small.starts_with(c));
    (text.chars().any(char::is_alphanumeric) && !is_credit).then_some(text)
}
