//! Neue Produkte vom Handy (ADR-0126). Bricht die Verbindung ab, weiß das Handy
//! nicht, ob seine Idee ankam, und schickt sie noch einmal. Jede Idee trägt
//! deshalb eine Kennung, und zu einer Kennung entsteht höchstens ein Projekt.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::{Journey, JourneyStore, NewJourney, mention, prepare};
use crate::attachments::{AttachmentStore, Kind, Selection, kind_of, set_for_project};
use crate::care::SystemDirRunner;
use crate::harness::HarnessKind;
use crate::project::{
    NewProject, ProjectEntry, ProjectKind, ProjectRegistry, StarterTemplate, Template,
    create_project, project_kind, validate_name,
};

/// So viele Fotos nimmt eine Idee mit.
pub const MAX_PHOTOS: usize = 3;
/// Das Handy verkleinert vorher, so groß wird keines.
const MAX_PHOTO: usize = 4 * 1024 * 1024;
/// So viel hält der Rechner für angefangene Fotos höchstens im Speicher.
const MAX_PENDING: usize = 6 * MAX_PHOTO;
const MAX_IDEA: usize = 20_000;
/// So viele Kennungen bleiben bekannt. Nachgefragt wird binnen Minuten.
const REMEMBERED: usize = 100;

const INVALID: &str = "Diese Anfrage vom Handy ist unvollständig.";

/// Eine Idee, wie das Handy sie schickt.
#[derive(Debug, Clone)]
pub struct Idea {
    /// Vom Handy gewürfelt, bei jedem neuen Versuch dieselbe.
    pub key: String,
    pub name: String,
    pub text: String,
    /// `de` oder `en`.
    pub language: String,
    /// Kennungen der Fotos, die dazugehören.
    pub photos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Begun {
    /// Diese Fotos fehlen noch. Angelegt ist nichts.
    Missing(Vec<String>),
    /// `fresh`: Der Weg ist eben erst entstanden und kann losgehen.
    There { project: ProjectEntry, fresh: bool },
}

/// Was zu einer Kennung schon geschah.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    key: String,
    path: PathBuf,
    /// Kennung in der Projektliste, sobald alles steht.
    #[serde(default)]
    project: Option<String>,
}

/// Wo neue Produkte entstehen und wo sie vermerkt werden.
pub struct Outset<'a> {
    /// Merkt sich die Kennungen.
    pub file: &'a Path,
    /// Ordner für neue Projekte.
    pub parent: &'a Path,
    pub projects: &'a ProjectRegistry,
    pub journeys: &'a JourneyStore,
    pub attachments: &'a AttachmentStore,
}

fn is_key(key: &str) -> bool {
    (8..=40).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Hier liegen die Fotos, bis es das Projekt gibt.
fn waiting_set(key: &str) -> Result<String, String> {
    if is_key(key) {
        Ok(format!("handy-{key}"))
    } else {
        Err(INVALID.into())
    }
}

fn is_photo(name: &str, photo: &str) -> bool {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem) == format!("foto-{photo}")
}

impl Outset<'_> {
    /// Legt Projekt und Weg an, oder findet beides wieder. `builder` nennt den
    /// Agenten und ob er im Hintergrund prüfen darf. Gefragt wird nur, wenn
    /// wirklich etwas entsteht.
    pub fn begin(
        &self,
        idea: &Idea,
        now: i64,
        builder: impl FnOnce() -> Result<(HarnessKind, bool), String>,
    ) -> Result<Begun, String> {
        let set = waiting_set(&idea.key)?;
        crate::storage::with_path_lock(self.file, || {
            let mut known: Vec<Known> =
                crate::damaged::read(self.file).map_err(|e| e.to_string())?;
            let before = known.iter().position(|k| k.key == idea.key);
            if let Some(id) = before.and_then(|at| known[at].project.as_ref()) {
                let list = self.projects.load().map_err(|e| e.to_string())?;
                let found = list.projects.into_iter().find(|p| &p.id == id);
                let project = found.ok_or("Dieses Produkt gibt es am Rechner nicht mehr.")?;
                return Ok(Begun::There {
                    project,
                    fresh: false,
                });
            }

            let text = idea.text.trim();
            if text.is_empty() {
                return Err("Beschreibe zuerst, was entstehen soll.".into());
            }
            if text.chars().count() > MAX_IDEA || idea.photos.len() > MAX_PHOTOS {
                return Err(INVALID.into());
            }
            let name = validate_name(&idea.name).map_err(|e| e.to_string())?;
            let files = match self.photos(&set, &idea.photos)? {
                Ok(files) => files,
                Err(missing) => return Ok(Begun::Missing(missing)),
            };
            let (harness, hooks) = builder()?;

            // Brach der Rechner selbst mittendrin ab, geht es in seinem Ordner
            // weiter. Fremde Ordner haben diese Markierung nicht.
            let started = before
                .map(|at| known[at].path.clone())
                .filter(|path| project_kind(path).is_some());
            let path = match started {
                Some(path) => path,
                None => {
                    let path = self.free_folder(&name)?;
                    known.retain(|k| k.key != idea.key);
                    known.push(Known {
                        key: idea.key.clone(),
                        path: path.clone(),
                        project: None,
                    });
                    self.remember(&mut known)?;
                    self.create(&path)?;
                    path
                }
            };
            // Gab es den Namen schon, heißt auch das Produkt wie sein Ordner.
            let folder = path.file_name().unwrap_or_default().to_string_lossy();
            let project = self
                .projects
                .include(&path, &folder, now)
                .map_err(|e| e.to_string())?;
            let path = &project.path;
            let journey = self.journeys.get(path).map_err(|e| e.to_string())?;
            let fresh = journey.is_none();
            if fresh {
                let base = prepare(path)?;
                let mut text = text.to_string();
                if !files.is_empty() {
                    let names = self
                        .attachments
                        .hand_over(&Selection { set, files }, &set_for_project(path))
                        .map_err(|e| e.to_string())?;
                    text = mention(&text, &names, idea.language == "en");
                }
                let new = NewJourney {
                    project: path.clone(),
                    name: project.name.clone(),
                    idea: text,
                    harness,
                    language: if idea.language == "en" { "en" } else { "de" }.into(),
                    // Vom Handy aus entsteht erst nur das Bild.
                    trust: false,
                    hooks,
                    helper: None,
                };
                self.journeys
                    .put(&Journey::new(new, &base, now))
                    .map_err(|e| e.to_string())?;
            }
            if let Some(entry) = known.iter_mut().find(|k| k.key == idea.key) {
                entry.project = Some(project.id.clone());
            }
            self.remember(&mut known)?;
            Ok(Begun::There { project, fresh })
        })
    }

    fn remember(&self, known: &mut Vec<Known>) -> Result<(), String> {
        let old = known.len().saturating_sub(REMEMBERED);
        known.drain(..old);
        let text = serde_json::to_string_pretty(known).map_err(|e| e.to_string())?;
        crate::storage::write_atomic(self.file, text.as_bytes()).map_err(|e| e.to_string())
    }

    /// Dateinamen der Fotos, oder die Kennungen der fehlenden.
    fn photos(
        &self,
        set: &str,
        wanted: &[String],
    ) -> Result<Result<Vec<String>, Vec<String>>, String> {
        if !wanted.iter().all(|photo| is_key(photo)) {
            return Err(INVALID.into());
        }
        let here = self.attachments.list(set).map_err(|e| e.to_string())?;
        let find = |photo: &String| here.iter().find(|file| is_photo(&file.name, photo));
        let missing: Vec<String> = wanted
            .iter()
            .filter(|p| find(p).is_none())
            .cloned()
            .collect();
        Ok(if missing.is_empty() {
            Ok(wanted
                .iter()
                .filter_map(find)
                .map(|f| f.name.clone())
                .collect())
        } else {
            Err(missing)
        })
    }

    /// „Rezepte“, dann „Rezepte 2“. Das Handy sieht nicht, was es schon gibt.
    fn free_folder(&self, name: &str) -> Result<PathBuf, String> {
        if !self.parent.is_dir() {
            // Ohne Pfad, denn die Meldung geht ans Handy.
            return Err("Der Ordner für neue Produkte fehlt am Rechner. Wähle dort unter „Handy“ einen anderen.".into());
        }
        std::iter::once(name.to_string())
            .chain((2..).map(|n| format!("{name} {n}")))
            .map(|name| self.parent.join(name))
            .find(|path| path.symlink_metadata().is_err())
            .ok_or_else(|| INVALID.into())
    }

    fn create(&self, path: &Path) -> Result<(), String> {
        let folder = path.file_name().unwrap_or_default();
        let request = NewProject {
            kind: ProjectKind::App,
            parent: self.parent.to_path_buf(),
            name: folder.to_string_lossy().into_owned(),
            starter: StarterTemplate::default(),
            design: None,
        };
        // Vorlage und Git-Programm braucht nur ein Spiel.
        create_project(&request, &SystemDirRunner, None, &Template::game_studios())
            .map(drop)
            .map_err(|e| e.to_string())
    }
}

/// Ein Stück eines Fotos, ab Byte `from`.
#[derive(Debug, Clone, Copy)]
pub struct PhotoPiece<'a> {
    pub key: &'a str,
    pub photo: &'a str,
    pub from: usize,
    /// Bytes des ganzen Fotos.
    pub total: usize,
    pub data: &'a [u8],
}

/// Fotos, die gerade ankommen. Eine Nachricht vom Handy fasst nur ein Stück.
#[derive(Default)]
pub struct IncomingPhotos(Mutex<HashMap<(String, String), Vec<u8>>>);

impl IncomingPhotos {
    /// Nimmt das nächste Stück an und legt das Foto ab, sobald es ganz da ist.
    /// Ein neuer Versuch beginnt wieder bei null.
    pub fn add(&self, store: &AttachmentStore, piece: PhotoPiece<'_>) -> Result<(), String> {
        const TORN: &str = "Das Foto kam nicht vollständig an. Versuch es noch einmal.";
        let set = waiting_set(piece.key)?;
        if !is_key(piece.photo) || piece.data.is_empty() {
            return Err(INVALID.into());
        }
        if piece.total > MAX_PHOTO {
            return Err("Dieses Foto ist zu groß.".into());
        }
        let id = (piece.key.to_string(), piece.photo.to_string());
        let bytes = {
            let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if piece.from == 0 {
                pending.remove(&id);
                // Liegengebliebenes macht Platz. Wer es noch schickt, beginnt neu.
                if pending.values().map(Vec::len).sum::<usize>() + piece.total > MAX_PENDING {
                    pending.clear();
                }
                pending.insert(id.clone(), Vec::new());
            }
            let bytes = pending.get_mut(&id).ok_or(TORN)?;
            if bytes.len() != piece.from || piece.from + piece.data.len() > piece.total {
                pending.remove(&id);
                return Err(TORN.into());
            }
            bytes.extend_from_slice(piece.data);
            if bytes.len() < piece.total {
                return Ok(());
            }
            pending.remove(&id).unwrap_or_default()
        };
        if kind_of(&bytes) != Kind::Image {
            return Err("Das ist kein Foto, das ein Agent ansehen kann.".into());
        }
        let there = store.list(&set).map_err(|e| e.to_string())?;
        if there.iter().any(|file| is_photo(&file.name, piece.photo)) {
            return Ok(());
        }
        store
            .add_bytes(&set, &format!("foto-{}", piece.photo), &bytes)
            .map(drop)
            .map_err(|e| e.to_string())
    }
}
