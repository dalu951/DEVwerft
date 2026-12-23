//! Sprache zu Text mit whisper.cpp, nur mit dem Prozessor dieses Rechners.

use std::ffi::c_void;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::Deserialize;
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperVadContext,
    WhisperVadContextParams, WhisperVadParams,
};

use crate::audio::RATE;
use crate::error::SpeechError;

/// Whisper versteht höchstens 30 Sekunden am Stück.
const PIECE_SECONDS: f32 = 26.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    De,
    En,
}

impl Language {
    fn code(self) -> &'static str {
        match self {
            Self::De => "de",
            Self::En => "en",
        }
    }

    /// Bringt das Modell auf Fachwörter, sonst wird aus „Pull Request“ etwas
    /// anderes.
    fn hint(self) -> &'static str {
        match self {
            Self::De => {
                "Auftrag an ein Programm: App, Login, Button, Git, Commit, Branch, Pull Request, API, Tests."
            }
            Self::En => {
                "Task for a program: app, login, button, Git, commit, branch, pull request, API, tests."
            }
        }
    }
}

/// Die Dateien eines geladenen Sprachmodells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFiles {
    pub speech: PathBuf,
    /// Findet, wo überhaupt gesprochen wird.
    pub voice: PathBuf,
}

/// Verbindung zu einer laufenden Umwandlung: anhalten und Fortschritt.
#[derive(Debug, Default)]
pub struct Job {
    stop: AtomicBool,
    percent: AtomicU32,
}

impl Job {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn percent(&self) -> u32 {
        self.percent.load(Ordering::Relaxed)
    }

    pub fn set_percent(&self, percent: u32) {
        self.percent.store(percent.min(100), Ordering::Relaxed);
    }
}

pub trait Recognizer: Send + Sync {
    /// Wandelt eine Aufnahme mit 16.000 Werten je Sekunde in Text um. Leer, wenn
    /// niemand spricht.
    fn recognize(
        &self,
        files: &ModelFiles,
        samples: &[f32],
        language: Language,
        job: &Job,
    ) -> Result<String, SpeechError>;
}

/// Ob der Prozessor kann, wofür whisper.cpp hier übersetzt ist. Ohne diese
/// Befehle würde nicht die Erkennung scheitern, sondern die App abstürzen.
pub fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi2");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

pub struct Whisper;

impl Recognizer for Whisper {
    fn recognize(
        &self,
        files: &ModelFiles,
        samples: &[f32],
        language: Language,
        job: &Job,
    ) -> Result<String, SpeechError> {
        if !supported() {
            return Err(SpeechError::Unsupported);
        }
        // Sonst schreibt whisper.cpp auf die Konsole.
        whisper_rs::install_logging_hooks();
        // Aus Rauschen erfindet Whisper ganze Sätze. Es bekommt deshalb nur, was
        // Sprache ist.
        let pieces = pieces(&speech(files, samples)?, samples.len());
        if pieces.is_empty() {
            return Ok(String::new());
        }
        let context =
            WhisperContext::new_with_params(&files.speech, WhisperContextParameters::default())
                .map_err(failed)?;
        let mut text = String::new();
        for (i, piece) in pieces.iter().enumerate() {
            let sound: Vec<f32> = piece
                .iter()
                .flat_map(|part| samples[part.clone()].iter().copied())
                .collect();
            text.push_str(&understand(&context, sound, language, job)?);
            text.push(' ');
            job.set_percent(((i + 1) * 100 / pieces.len()) as u32);
        }
        Ok(text)
    }
}

fn failed(err: whisper_rs::WhisperError) -> SpeechError {
    SpeechError::Recognition(err.to_string())
}

/// Die Abschnitte, in denen gesprochen wird.
fn speech(files: &ModelFiles, samples: &[f32]) -> Result<Vec<Range<usize>>, SpeechError> {
    let mut settings = WhisperVadContextParams::default();
    settings.set_n_threads(threads());
    let mut finder =
        WhisperVadContext::new(&files.voice.to_string_lossy(), settings).map_err(failed)?;
    let mut params = WhisperVadParams::new();
    // Ein Atemholen trennt keinen Satz, und der Anlaut bleibt dran.
    params.set_min_silence_duration(400);
    params.set_speech_pad(200);
    params.set_max_speech_duration(PIECE_SECONDS - 1.0);
    let found = finder
        .segments_from_samples(params, samples)
        .map_err(failed)?;
    // Die Zeiten sind Hundertstelsekunden.
    let place = |time: f32| ((time / 100.0 * RATE as f32) as usize).min(samples.len());
    Ok(found
        .map(|part| place(part.start)..place(part.end))
        .filter(|part| !part.is_empty())
        .collect())
}

/// Fasst Abschnitte zu Stücken zusammen, die Whisper am Stück versteht.
/// Geschnitten wird nur in Pausen.
fn pieces(parts: &[Range<usize>], len: usize) -> Vec<Vec<Range<usize>>> {
    let limit = (PIECE_SECONDS * RATE as f32) as usize;
    let mut pieces: Vec<Vec<Range<usize>>> = Vec::new();
    let mut size = limit;
    let mut heard = 0;
    for part in parts {
        // Der Rand zweier Abschnitte überlappt sich manchmal. Doppeltes würde
        // auch doppelt geschrieben.
        let part = part.start.max(heard)..part.end.min(len);
        if part.is_empty() {
            continue;
        }
        heard = part.end;
        if size + part.len() > limit {
            pieces.push(Vec::new());
            size = 0;
        }
        size += part.len();
        if let Some(piece) = pieces.last_mut() {
            piece.push(part);
        }
    }
    pieces
}

fn understand(
    context: &WhisperContext,
    mut sound: Vec<f32>,
    language: Language,
    job: &Job,
) -> Result<String, SpeechError> {
    // Sehr kurze Aufnahmen verarbeitet whisper.cpp nicht oder fehlerhaft.
    sound.resize(sound.len().max(RATE as usize * 3 / 2), 0.0);
    let mut state = context.create_state().map_err(failed)?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(language.code()));
    params.set_initial_prompt(language.hint());
    params.set_n_threads(threads());
    params.set_audio_ctx(window(sound.len()));
    // Keine Geräusche wie „[Musik]“.
    params.set_suppress_nst(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    // `set_abort_callback_safe` deutet in whisper-rs 0.16 den Zeiger falsch.
    // SAFETY: `job` lebt länger als `full`, und `stopped` liest nur.
    unsafe {
        params.set_abort_callback(Some(stopped));
        params.set_abort_callback_user_data(std::ptr::from_ref(job) as *mut c_void);
    }
    let result = state.full(params, &sound);
    if job.stopped() {
        return Err(SpeechError::Stopped);
    }
    result.map_err(failed)?;
    let mut text = String::new();
    for segment in state.as_iter() {
        text.push_str(&segment.to_str_lossy().map_err(failed)?);
    }
    Ok(text)
}

unsafe extern "C" fn stopped(job: *mut c_void) -> bool {
    // SAFETY: Oben zeigt der Wert auf einen `Job`.
    unsafe { &*(job as *const Job) }.stopped()
}

fn threads() -> i32 {
    // Ein Kern bleibt für die Oberfläche. Ab acht wird es kaum noch schneller.
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    cores.saturating_sub(1).clamp(1, 8) as i32
}

/// Whisper rechnet immer 30 Sekunden (1500 Schritte), auch wenn kaum etwas
/// gesagt wurde. Kürzere Stücke brauchen nur ihren Teil, mit etwas Luft: Zu
/// knapp bemessen wiederholt sich das Modell.
fn window(samples: usize) -> i32 {
    let steps = (samples as f32 / RATE as f32 * 50.0) as i32;
    (steps + 128).clamp(512, 1500)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kurze_stuecke_rechnen_weniger() {
        let seconds = |s: usize| window(s * RATE as usize);
        assert_eq!(seconds(2), 512);
        assert_eq!(seconds(20), 1128);
        assert_eq!(seconds(120), 1500);
        assert!((1..=8).contains(&threads()));
    }

    #[test]
    fn schneidet_nur_in_pausen_und_nichts_doppelt() {
        let s = RATE as usize;
        assert!(pieces(&[], 100 * s).is_empty());
        let parts = [s..10 * s, 9 * s..20 * s, 21 * s..30 * s, 31 * s..56 * s];
        let cut = pieces(&parts, 55 * s);
        assert_eq!(cut.len(), 3);
        assert_eq!(
            cut.concat(),
            [s..10 * s, 10 * s..20 * s, 21 * s..30 * s, 31 * s..55 * s]
        );
    }
}
