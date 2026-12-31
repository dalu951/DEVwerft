//! Projektliste (ADR-0016): welche Projektordner Devwerft kennt und welches
//! gerade gewählt ist. Die Liste liegt als JSON im App-Ordner des Nutzers, die
//! Projekte selbst bleiben, wo sie sind.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::create::{ProjectKind, project_kind};

/// Ein bekanntes Projekt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEntry {
    /// Stabile Kennung, bleibt beim Umbenennen gleich.
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    /// Zuletzt gewählt (Sekunden seit 1970), für die Sortierung.
    #[serde(default)]
    pub opened: i64,
}

/// Ein Projekt, wie die Oberfläche es anzeigt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub opened: i64,
    /// Art aus `.devwerft/project.json`, falls vorhanden.
    pub kind: Option<ProjectKind>,
    /// Der Ordner existiert nicht mehr (verschoben oder Laufwerk fehlt).
    pub missing: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectList {
    #[serde(default)]
    pub projects: Vec<ProjectEntry>,
    #[serde(default)]
    pub active: Option<String>,
}

/// Was die Oberfläche bekommt: Projekte (zuletzt gewähltes zuerst) und das gewählte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Projects {
    pub projects: Vec<ProjectView>,
    pub active: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
pub enum RegistryError {
    #[error("Der Ordner existiert nicht: {0}")]
    NotADirectory(String),
    #[error("Dieses Projekt ist nicht (mehr) in der Liste.")]
    UnknownProject,
    #[error("Der Name darf nicht leer sein.")]
    EmptyName,
    #[error("Projektliste konnte nicht gelesen oder geschrieben werden: {0}")]
    Storage(String),
}

impl From<std::io::Error> for RegistryError {
    fn from(err: std::io::Error) -> Self {
        RegistryError::Storage(err.to_string())
    }
}

/// Liest und schreibt die Projektliste in einer Datei.
pub struct ProjectRegistry {
    file: PathBuf,
}

impl ProjectRegistry {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    pub fn load(&self) -> Result<ProjectList, RegistryError> {
        Ok(crate::damaged::read(&self.file)?)
    }

    fn save(&self, list: &ProjectList) -> Result<(), RegistryError> {
        let json = serde_json::to_string_pretty(list)
            .map_err(|e| RegistryError::Storage(e.to_string()))?;
        crate::storage::write_atomic(&self.file, (json + "\n").as_bytes())?;
        Ok(())
    }

    fn update<T>(
        &self,
        change: impl FnOnce(&mut ProjectList) -> Result<T, RegistryError>,
    ) -> Result<T, RegistryError> {
        crate::storage::with_path_lock(&self.file, || {
            let mut list = self.load()?;
            let out = change(&mut list)?;
            self.save(&list)?;
            Ok(out)
        })
    }

    /// Alle Projekte für die Anzeige, zuletzt gewähltes zuerst.
    pub fn view(&self) -> Result<Projects, RegistryError> {
        let list = self.load()?;
        let mut projects: Vec<ProjectView> = list
            .projects
            .iter()
            .map(|p| ProjectView {
                id: p.id.clone(),
                name: p.name.clone(),
                path: p.path.clone(),
                opened: p.opened,
                kind: project_kind(&p.path),
                missing: !p.path.is_dir(),
            })
            .collect();
        projects.sort_by(|a, b| {
            b.opened
                .cmp(&a.opened)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let active = list
            .active
            .filter(|id| list.projects.iter().any(|p| &p.id == id));
        Ok(Projects { projects, active })
    }

    /// Nimmt einen Ordner auf und wählt ihn. Ist er schon bekannt, wird nur gewählt.
    /// Ohne Namen gilt der Ordnername.
    pub fn add(
        &self,
        path: &Path,
        name: Option<&str>,
        now: i64,
    ) -> Result<ProjectEntry, RegistryError> {
        self.insert(path, name, now, true)
    }

    fn insert(
        &self,
        path: &Path,
        name: Option<&str>,
        now: i64,
        choose: bool,
    ) -> Result<ProjectEntry, RegistryError> {
        if !path.is_dir() {
            return Err(RegistryError::NotADirectory(path.display().to_string()));
        }
        let path = normalize(path);
        self.update(|list| {
            if let Some(found) = list.projects.iter_mut().find(|p| p.path == path) {
                found.opened = now;
                if let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) {
                    found.name = name.to_string();
                }
                let found = found.clone();
                if choose || list.active.is_none() {
                    list.active = Some(found.id.clone());
                }
                return Ok(found);
            }
            let name = name
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| folder_name(&path));
            let entry = ProjectEntry {
                id: unique_id(&name, &list.projects),
                name,
                path,
                opened: now,
            };
            if choose || list.active.is_none() {
                list.active = Some(entry.id.clone());
            }
            list.projects.push(entry.clone());
            Ok(entry)
        })
    }

    /// Nimmt einen Ordner auf, ohne ihn zu wählen: Am Rechner arbeitet vielleicht
    /// gerade jemand in einem anderen Projekt (ADR-0126).
    pub fn include(
        &self,
        path: &Path,
        name: &str,
        now: i64,
    ) -> Result<ProjectEntry, RegistryError> {
        self.insert(path, Some(name), now, false)
    }

    /// Wählt ein Projekt.
    pub fn activate(&self, id: &str, now: i64) -> Result<ProjectEntry, RegistryError> {
        self.update(|list| {
            let entry = list
                .projects
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or(RegistryError::UnknownProject)?;
            entry.opened = now;
            list.active = Some(entry.id.clone());
            Ok(entry.clone())
        })
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), RegistryError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(RegistryError::EmptyName);
        }
        self.update(|list| {
            let entry = list
                .projects
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or(RegistryError::UnknownProject)?;
            entry.name = name.to_string();
            Ok(())
        })
    }

    /// Entfernt ein Projekt nur aus der Liste, der Ordner bleibt unberührt.
    /// War es gewählt, rückt das zuletzt genutzte nach.
    pub fn remove(&self, id: &str) -> Result<(), RegistryError> {
        self.update(|list| {
            let before = list.projects.len();
            list.projects.retain(|p| p.id != id);
            if list.projects.len() == before {
                return Err(RegistryError::UnknownProject);
            }
            if list.active.as_deref() == Some(id) {
                list.active = list
                    .projects
                    .iter()
                    .max_by_key(|p| p.opened)
                    .map(|p| p.id.clone());
            }
            Ok(())
        })
    }
}

/// Ein Ordner soll nur einmal in der Liste stehen, egal ob mit `..`, Symlink
/// oder Schrägstrich am Ende gewählt.
fn normalize(path: &Path) -> PathBuf {
    dunce_canonical(path).unwrap_or_else(|| path.to_path_buf())
}

/// `canonicalize` liefert unter Windows `\\?\C:\…`; das Präfix wird für die
/// Anzeige und den Vergleich entfernt.
fn dunce_canonical(path: &Path) -> Option<PathBuf> {
    let canonical = fs::canonicalize(path).ok()?;
    let text = canonical.to_string_lossy();
    Some(match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => canonical,
    })
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

/// Kennung aus dem Namen: Kleinbuchstaben, Ziffern und Bindestriche, bei
/// Gleichstand mit Zähler.
fn unique_id(name: &str, existing: &[ProjectEntry]) -> String {
    let mut base = String::new();
    for ch in name.to_lowercase().chars() {
        let ch = match ch {
            'ä' => "ae".to_string(),
            'ö' => "oe".to_string(),
            'ü' => "ue".to_string(),
            'ß' => "ss".to_string(),
            c if c.is_ascii_alphanumeric() => c.to_string(),
            _ => "-".to_string(),
        };
        base.push_str(&ch);
    }
    let base: String = base
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() {
        "projekt".to_string()
    } else {
        base
    };
    let taken = |id: &str| existing.iter().any(|p| p.id == id);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .expect("es gibt immer eine freie Kennung")
}

/// Liegt `path` im Projekt `root` (oder ist es selbst)? Für die Zuordnung
/// laufender Agenten, deren Arbeitsordner ein Unterordner sein kann.
pub fn belongs_to(root: &Path, path: &Path) -> bool {
    let root = normalize(root);
    let path = normalize(path);
    path.starts_with(&root)
}
