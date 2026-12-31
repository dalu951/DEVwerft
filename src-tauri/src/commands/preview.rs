//! Ändern per Klick in der Vorschau (ADR-0071). Hält je Projekt höchstens eine
//! Vorschau offen und reicht Klicks, Wünsche und kleine Änderungen weiter.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::attachments::{Attachment, Selection, set_for_project};
use devwerft_core::design::{
    ContrastProblem, DesignChoice, Knob, adjust, contrast_problems, derive, load,
};
use devwerft_core::journey::Retouch;
use devwerft_core::preview::{Clues, Failure, Pin, Preview, Scene, Session, Spot, compose};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use super::journey::{self, JourneyView};

struct Slot {
    stop: Arc<AtomicBool>,
    /// `None`, solange das Produkt noch startet.
    preview: Option<Arc<Preview>>,
}

#[derive(Default)]
pub struct Previews {
    open: Mutex<HashMap<PathBuf, Slot>>,
}

impl Previews {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Slot>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Macht Platz für eine neue Vorschau. Eine frühere endet.
    fn begin(&self, project: &Path) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let slot = Slot {
            stop: Arc::clone(&stop),
            preview: None,
        };
        if let Some(old) = self.lock().insert(project.to_path_buf(), slot) {
            old.stop.store(true, Ordering::Relaxed);
        }
        stop
    }

    /// Legt die fertige Vorschau ab, falls sie noch gewollt ist.
    fn ready(
        &self,
        project: &Path,
        stop: &Arc<AtomicBool>,
        preview: Preview,
    ) -> Option<Arc<Preview>> {
        let mut open = self.lock();
        let slot = open
            .get_mut(project)
            .filter(|s| Arc::ptr_eq(&s.stop, stop))?;
        let preview = Arc::new(preview);
        slot.preview = Some(Arc::clone(&preview));
        Some(preview)
    }

    fn get(&self, project: &Path) -> Result<Arc<Preview>, Failure> {
        self.lock()
            .get(project)
            .and_then(|s| s.preview.clone())
            .ok_or(Failure::Closed)
    }

    fn close(&self, project: &Path) {
        if let Some(slot) = self.lock().remove(project) {
            slot.stop.store(true, Ordering::Relaxed);
        }
    }
}

fn other(err: impl std::fmt::Display) -> Failure {
    Failure::Other {
        message: err.to_string(),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(other)?
}

type Opened<'a> = State<'a, Arc<Previews>>;

/// Startet Produkt und Browser und zeigt die Startseite.
#[tauri::command]
pub async fn preview_open(
    app: AppHandle,
    project: PathBuf,
    previews: Opened<'_>,
) -> Result<Scene, Failure> {
    let previews = Arc::clone(&previews);
    blocking(move || {
        let language = journey::language(&app, &project).map_err(other)?;
        let browser = journey::browser_dir(&app).map_err(other)?;
        let env = super::keys::env(&app, &project).map_err(other)?;
        let stop = previews.begin(&project);
        let preview = Preview::open(
            project.clone(),
            env,
            &language,
            Some(browser),
            Arc::clone(&stop),
        )?;
        previews
            .ready(&project, &stop, preview)
            .ok_or(Failure::Closed)?
            .run(|s| s.scene())
    })
    .await
}

#[tauri::command]
pub fn preview_close(project: PathBuf, previews: Opened<'_>) {
    previews.close(&project);
}

/// Eine Eingabe auf der Seite.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Action {
    Look,
    Click { x: f64, y: f64 },
    Enter { text: String },
    Press { key: String },
    Scroll { by: f64 },
    ShowAs { phone: bool },
    Restart,
    Refresh,
}

fn act(session: &mut Session<'_>, action: Action) -> Result<Scene, Failure> {
    match action {
        Action::Look => Ok(()),
        Action::Click { x, y } => session.click(x, y),
        Action::Enter { text } => session.enter(&text),
        Action::Press { key } => session.press(&key),
        Action::Scroll { by } => session.scroll(by),
        Action::ShowAs { phone } => session.show_as(phone),
        Action::Restart => session.restart(),
        Action::Refresh => session.refresh(),
    }?;
    session.scene()
}

#[tauri::command]
pub async fn preview_act(
    project: PathBuf,
    action: Action,
    previews: Opened<'_>,
) -> Result<Scene, Failure> {
    let preview = previews.get(&project)?;
    blocking(move || preview.run(move |s| act(s, action))).await
}

/// Beschreibt ein Element des letzten Bildes.
#[tauri::command]
pub async fn preview_inspect(
    project: PathBuf,
    id: usize,
    previews: Opened<'_>,
) -> Result<Spot, Failure> {
    let preview = previews.get(&project)?;
    blocking(move || preview.run(move |s| s.inspect(id))).await
}

/// Hält ein Element als nummeriertes Bild fest, bis die Wünsche abgehen.
#[tauri::command]
pub async fn preview_mark(
    app: AppHandle,
    project: PathBuf,
    id: usize,
    number: usize,
    set: String,
    previews: Opened<'_>,
) -> Result<Attachment, Failure> {
    let preview = previews.get(&project)?;
    blocking(move || {
        let picture = preview.run(move |s| s.mark(id, number))?;
        super::attachments::store(&app)
            .map_err(other)?
            .add_bytes(&set, &format!("stelle-{number}.png"), &picture)
            .map_err(other)
    })
    .await
}

/// Schickt alle angehefteten Wünsche zusammen ab.
#[tauri::command]
pub async fn preview_send(
    app: AppHandle,
    project: PathBuf,
    set: String,
    pins: Vec<Pin>,
) -> Result<Option<JourneyView>, Failure> {
    blocking(move || {
        let english = journey::language(&app, &project).map_err(other)? == "en";
        let chosen = Selection {
            set,
            files: pins.iter().map(|p| p.picture.clone()).collect(),
        };
        // Erst prüfen, dann die Bilder zum Produkt legen.
        compose(&pins, &chosen.files, english).map_err(other)?;
        let names = super::attachments::store(&app)
            .map_err(other)?
            .hand_over(&chosen, &set_for_project(&project))
            .map_err(other)?;
        let wish = compose(&pins, &names, english).map_err(other)?;
        journey::add_wish(&app, &project, wish).map_err(other)
    })
    .await
}

/// Die Wahl des Projekts mit den noch nicht gespeicherten Änderungen.
fn adjusted(project: &Path, knobs: &[Knob]) -> Result<DesignChoice, Failure> {
    let choice = load(project)
        .map_err(other)?
        .ok_or_else(|| other("Dieses Projekt hat noch kein Design."))?;
    knobs
        .iter()
        .try_fold(choice, |choice, knob| adjust(&choice, knob).map_err(other))
}

#[derive(Debug, Serialize)]
pub struct Trying {
    pub scene: Scene,
    /// Texte, die mit der neuen Farbe schlecht zu lesen wären.
    pub problems: Vec<ContrastProblem>,
}

/// Zeigt ein geändertes Aussehen, ohne es zu speichern. Ohne `knobs` wieder das
/// gespeicherte.
#[tauri::command]
pub async fn preview_try(
    project: PathBuf,
    knobs: Vec<Knob>,
    previews: Opened<'_>,
) -> Result<Trying, Failure> {
    let preview = previews.get(&project)?;
    blocking(move || {
        let choice = (!knobs.is_empty())
            .then(|| adjusted(&project, &knobs))
            .transpose()?;
        let problems = choice
            .as_ref()
            .map(|c| contrast_problems(&derive(c)))
            .unwrap_or_default();
        let scene = preview.run(move |s| {
            s.try_out(choice.as_ref())?;
            s.scene()
        })?;
        Ok(Trying { scene, problems })
    })
    .await
}

/// Was sich ohne Agent ändern lässt.
#[derive(Debug, Deserialize)]
#[serde(tag = "what", rename_all = "kebab-case")]
pub enum Change {
    Text { clues: Clues, new: String },
    Design { knobs: Vec<Knob> },
}

#[derive(Debug, Serialize)]
pub struct Saved {
    pub view: Option<JourneyView>,
    /// `None`, wenn die Vorschau den neuen Stand nicht zeigen kann.
    pub scene: Option<Scene>,
    /// Der neue Text ist auf der Seite zu sehen.
    pub shown: bool,
}

/// Speichert eine kleine Änderung als eigenen Stand. Kein Agent, kein Budget.
#[tauri::command]
pub async fn preview_save(
    app: AppHandle,
    project: PathBuf,
    change: Change,
    label: String,
    previews: Opened<'_>,
) -> Result<Saved, Failure> {
    let preview = previews.get(&project).ok();
    blocking(move || {
        let (retouch, text) = match change {
            Change::Text { clues, new } => (
                Retouch::Text {
                    clues,
                    new: new.clone(),
                },
                Some(new),
            ),
            Change::Design { knobs } => (
                Retouch::Design {
                    choice: Box::new(adjusted(&project, &knobs)?),
                },
                None,
            ),
        };
        let view = journey::retouch(&app, &project, &retouch, &label).map_err(other)?;
        // Gespeichert ist es jetzt in jedem Fall.
        let after = preview.map(|p| {
            p.run(move |s| {
                s.refresh()?;
                let shown = text.is_none_or(|t| s.shows(&t).unwrap_or_default());
                Ok((s.scene()?, shown))
            })
        });
        let (scene, shown) = match after {
            Some(Ok((scene, shown))) => (Some(scene), shown),
            _ => (None, false),
        };
        Ok(Saved { view, scene, shown })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn je_projekt_eine_vorschau_und_die_letzte_gilt() {
        let previews = Previews::default();
        let project = Path::new("/p");
        let first = previews.begin(project);
        assert_eq!(previews.get(project).err(), Some(Failure::Closed));
        let second = previews.begin(project);
        assert!(first.load(Ordering::Relaxed));
        assert!(!second.load(Ordering::Relaxed));
        previews.close(project);
        assert!(second.load(Ordering::Relaxed));
        previews.close(project);
    }

    #[test]
    fn liest_die_angaben_der_oberflaeche() {
        let action = |json: &str| serde_json::from_str::<Action>(json).unwrap();
        assert!(matches!(
            action(r#"{"do":"show-as","phone":true}"#),
            Action::ShowAs { phone: true }
        ));
        assert!(matches!(
            action(r#"{"do":"click","x":1,"y":2.5}"#),
            Action::Click { .. }
        ));
        let change: Change = serde_json::from_str(
            r##"{"what":"design","knobs":[{"knob":"color","token":"color-primary","value":"#0f766e","dark":false},
                {"knob":"corners","value":16},{"knob":"font","heading":true,"value":"serif"}]}"##,
        )
        .unwrap();
        assert!(matches!(change, Change::Design { knobs } if knobs.len() == 3));
    }
}
