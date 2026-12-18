//! Speichert die Roadmap im Repository unter `.devwerft/roadmap.json`.
//!
//! So bleibt der Plan beim Nutzer, wird mit dem Code versioniert und ist in
//! jedem Klon verfügbar. Geschrieben wird atomar über eine temporäre Datei.

use std::fs;
use std::path::{Path, PathBuf};

use super::RoadmapError;
use super::model::Roadmap;

pub const DIR: &str = ".devwerft";
pub const FILE: &str = "roadmap.json";

pub fn path(repo: &Path) -> PathBuf {
    repo.join(DIR).join(FILE)
}

/// Lädt die Roadmap. `Ok(None)`, wenn das Projekt noch keine hat.
pub fn load(repo: &Path) -> Result<Option<Roadmap>, RoadmapError> {
    let file = path(repo);
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(RoadmapError::Io(err.to_string())),
    };
    let roadmap: Roadmap =
        serde_json::from_str(&text).map_err(|e| RoadmapError::Format(e.to_string()))?;
    roadmap.validate()?;
    Ok(Some(roadmap))
}

/// Prüft und speichert die Roadmap.
pub fn save(repo: &Path, roadmap: &Roadmap) -> Result<(), RoadmapError> {
    roadmap.validate()?;
    let file = path(repo);
    let dir = file.parent().expect("hat Elternordner");
    fs::create_dir_all(dir).map_err(|e| RoadmapError::Io(e.to_string()))?;
    let mut text =
        serde_json::to_string_pretty(roadmap).map_err(|e| RoadmapError::Format(e.to_string()))?;
    text.push('\n');
    let tmp = dir.join(format!("{FILE}.tmp"));
    fs::write(&tmp, text).map_err(|e| RoadmapError::Io(e.to_string()))?;
    fs::rename(&tmp, &file).map_err(|e| RoadmapError::Io(e.to_string()))
}

/// Lädt die Roadmap, ändert sie und speichert sie nur bei Erfolg.
pub fn update<T>(
    repo: &Path,
    change: impl FnOnce(&mut Roadmap) -> Result<T, RoadmapError>,
) -> Result<T, RoadmapError> {
    let mut roadmap = load(repo)?.ok_or(RoadmapError::Missing)?;
    let out = change(&mut roadmap)?;
    save(repo, &roadmap)?;
    Ok(out)
}
