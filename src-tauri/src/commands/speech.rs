//! Diktieren auf dem Gerät (ADR-0074). Fehler gehen als `[code] nachricht` an
//! die Oberfläche, die daraus Sätze in ihrer Sprache macht.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use devwerft_core::browse;
use devwerft_core::diagnostics::fault;
use devwerft_speech::{
    Dictation, Language, Models, Progress, SpeechError, SystemMicrophone, Whisper, catalog,
    supported, voice,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::blocking;

pub struct Speech {
    models: Models,
    dictation: Dictation,
    download: Mutex<Option<(Download, Arc<AtomicBool>)>>,
}

/// Der laufende oder zuletzt gescheiterte Download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Download {
    model: String,
    running: bool,
    /// Geladene Byte.
    done: u64,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Offer {
    id: String,
    size: u64,
    installed: bool,
}

#[derive(Debug, Serialize)]
pub struct Status {
    /// Ob der Prozessor dafür reicht.
    supported: bool,
    models: Vec<Offer>,
    chosen: Option<String>,
    download: Option<Download>,
}

pub fn create(app: &AppHandle) -> tauri::Result<Speech> {
    let root = app.path().app_local_data_dir()?.join("speech");
    Ok(Speech::new(Models::new(root, catalog(), voice())))
}

impl Speech {
    fn new(models: Models) -> Self {
        Self {
            models,
            dictation: Dictation::new(Box::new(SystemMicrophone), Box::new(Whisper)),
            download: Mutex::default(),
        }
    }

    /// Schließt das Mikrofon und verwirft, was aufgenommen wurde.
    pub fn silence(&self) {
        self.dictation.cancel_all();
    }

    fn lock(&self) -> MutexGuard<'_, Option<(Download, Arc<AtomicBool>)>> {
        self.download.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn status(&self) -> Status {
        Status {
            supported: supported(),
            models: self
                .models
                .catalog()
                .iter()
                .map(|m| Offer {
                    id: m.id.clone(),
                    size: m.size,
                    installed: self.models.installed(&m.id),
                })
                .collect(),
            chosen: self.models.chosen(),
            download: self.lock().as_ref().map(|(download, _)| download.clone()),
        }
    }

    fn begin(&self, id: &str) -> Result<Arc<AtomicBool>, SpeechError> {
        if !supported() {
            return Err(SpeechError::Unsupported);
        }
        if !self.models.catalog().iter().any(|m| m.id == id) {
            return Err(SpeechError::UnknownModel);
        }
        let mut current = self.lock();
        if current.as_ref().is_some_and(|(d, _)| d.running) {
            return Err(SpeechError::Busy);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let download = Download {
            model: id.into(),
            running: true,
            done: 0,
            error: None,
        };
        *current = Some((download, Arc::clone(&stop)));
        Ok(stop)
    }

    fn update(&self, change: impl FnOnce(&mut Download)) {
        if let Some((download, _)) = self.lock().as_mut() {
            change(download);
        }
    }

    fn end(&self, result: Result<(), SpeechError>) {
        match result {
            Err(err) if err != SpeechError::Stopped => self.update(|d| {
                d.running = false;
                d.error = Some(err.to_wire());
            }),
            _ => *self.lock() = None,
        }
    }
}

fn wire(err: SpeechError) -> String {
    err.to_wire()
}

#[tauri::command]
pub async fn speech_status(app: AppHandle) -> Result<Status, String> {
    blocking(move || Ok::<_, String>(app.state::<Speech>().status())).await
}

/// Beginnt mit dem Laden und kehrt sofort zurück.
#[tauri::command]
pub fn speech_install(app: AppHandle, id: String, speech: State<'_, Speech>) -> Result<(), String> {
    let stop = speech.begin(&id).map_err(wire)?;
    std::thread::spawn(move || {
        let speech = app.state::<Speech>();
        let result = speech.models.install(&id, &stop, &mut |done| {
            speech.update(|download| download.done = done);
        });
        speech.end(result);
    });
    Ok(())
}

#[tauri::command]
pub fn speech_install_stop(speech: State<'_, Speech>) {
    if let Some((_, stop)) = speech.lock().as_ref() {
        stop.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn speech_choose(id: String, speech: State<'_, Speech>) -> Result<(), String> {
    speech.models.choose(&id).map_err(wire)
}

#[tauri::command]
pub async fn speech_remove(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || {
        let speech = app.state::<Speech>();
        if speech.lock().as_ref().is_some_and(|(d, _)| d.running) {
            return Err(wire(SpeechError::Busy));
        }
        speech.models.remove(&id).map_err(wire)
    })
    .await
}

/// Öffnet die Seite mit Herkunft und Lizenz der Sprachmodelle.
#[tauri::command]
pub async fn speech_open_source() -> Result<(), String> {
    blocking(|| browse::link("https://huggingface.co/ggerganov/whisper.cpp")).await
}

/// Öffnet das Mikrofon. Das System kann vorher um Erlaubnis fragen.
#[tauri::command]
pub async fn speech_start(app: AppHandle) -> Result<u64, String> {
    blocking(move || {
        let speech = app.state::<Speech>();
        speech.dictation.start(&speech.models).map_err(wire)
    })
    .await
}

#[tauri::command]
pub async fn speech_progress(app: AppHandle, id: u64) -> Result<Progress, String> {
    blocking(move || app.state::<Speech>().dictation.progress(id).map_err(wire)).await
}

/// Schließt das Mikrofon und liefert den Text.
#[tauri::command]
pub async fn speech_finish(app: AppHandle, id: u64, language: Language) -> Result<String, String> {
    blocking(move || {
        let speech = app.state::<Speech>();
        let result = speech.dictation.finish(id, &speech.models, language);
        if let Err(err @ (SpeechError::Recognition(_) | SpeechError::Io(_))) = &result {
            fault("Diktat nicht umgewandelt", err);
        }
        result.map_err(wire)
    })
    .await
}

#[tauri::command]
pub async fn speech_cancel(app: AppHandle, id: u64) -> Result<(), String> {
    blocking(move || {
        app.state::<Speech>().dictation.cancel(id);
        Ok::<(), String>(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_ein_download_gleichzeitig_und_fehler_bleiben_sichtbar() {
        let dir = tempfile::tempdir().unwrap();
        let speech = Speech::new(Models::new(dir.path().into(), catalog(), voice()));
        let status = speech.status();
        assert!(status.chosen.is_none() && status.download.is_none());
        assert!(status.models.iter().all(|m| !m.installed));

        speech.begin("small").unwrap();
        assert_eq!(speech.begin("large").unwrap_err(), SpeechError::Busy);
        speech.update(|download| download.done = 7);
        assert_eq!(speech.status().download.unwrap().done, 7);
        speech.end(Err(SpeechError::Checksum));
        let download = speech.status().download.unwrap();
        assert!(!download.running);
        assert!(download.error.unwrap().starts_with("[checksum] "));

        // Selbst angehalten ist kein Fehler.
        speech.begin("small").unwrap();
        speech.end(Err(SpeechError::Stopped));
        assert!(speech.status().download.is_none());
        speech.begin("small").unwrap();
        speech.end(Ok(()));
        assert!(speech.status().download.is_none());

        assert_eq!(
            speech.begin("unbekannt").unwrap_err(),
            SpeechError::UnknownModel
        );
        assert!(speech.status().download.is_none());
    }
}
