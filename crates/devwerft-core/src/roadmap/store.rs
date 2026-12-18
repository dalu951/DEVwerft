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

/// Ordner mit früheren Ständen für „Rückgängig“.
pub const VERSIONS: &str = "versionen";
/// So viele frühere Stände bleiben erhalten.
pub const KEEP_VERSIONS: usize = 30;

fn versions_dir(repo: &Path) -> PathBuf {
    repo.join(DIR).join(VERSIONS)
}

fn versions(repo: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(versions_dir(repo))
        .map(|dir| {
            dir.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Wie [`save`], legt aber vorher den bisherigen Stand als Version ab.
pub fn save_version(repo: &Path, roadmap: &Roadmap) -> Result<(), RoadmapError> {
    roadmap.validate()?;
    let current = path(repo);
    if current.is_file() {
        let dir = versions_dir(repo);
        fs::create_dir_all(&dir).map_err(|e| RoadmapError::Io(e.to_string()))?;
        let next = versions(repo)
            .last()
            .and_then(|p| p.file_stem()?.to_str()?.parse::<u64>().ok())
            .map_or(1, |n| n + 1);
        fs::copy(&current, dir.join(format!("{next:06}.json")))
            .map_err(|e| RoadmapError::Io(e.to_string()))?;
        let all = versions(repo);
        for old in all.iter().take(all.len().saturating_sub(KEEP_VERSIONS)) {
            let _ = fs::remove_file(old);
        }
    }
    save(repo, roadmap)
}

/// Anzahl der Stände, zu denen „Rückgängig“ zurückkehren kann.
pub fn undo_steps(repo: &Path) -> usize {
    versions(repo).len()
}

/// Stellt den letzten gesicherten Stand wieder her.
pub fn undo(repo: &Path) -> Result<Roadmap, RoadmapError> {
    let last = versions(repo)
        .pop()
        .ok_or_else(|| RoadmapError::Invalid("Es gibt nichts rückgängig zu machen".into()))?;
    let text = fs::read_to_string(&last).map_err(|e| RoadmapError::Io(e.to_string()))?;
    let roadmap: Roadmap =
        serde_json::from_str(&text).map_err(|e| RoadmapError::Format(e.to_string()))?;
    save(repo, &roadmap)?;
    fs::remove_file(&last).map_err(|e| RoadmapError::Io(e.to_string()))?;
    Ok(roadmap)
}
