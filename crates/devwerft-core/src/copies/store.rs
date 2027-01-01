//! Einstellungen je Projekt und das Verzeichnis der Arbeitskopien.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{CopyError, command, project_key, real};
use crate::storage::{with_path_lock, write_atomic};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopySettings {
    /// Befehle, die eine neue Arbeitskopie startklar machen, einer je Zeile.
    #[serde(default)]
    pub setup: String,
    /// Dateien, die Git nicht mitbringt, relativ zum Projekt.
    #[serde(default)]
    pub carry: Vec<String>,
    /// Ordner für neue Arbeitskopien. `None`: im Datenordner der App.
    #[serde(default)]
    pub place: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Record {
    pub project: PathBuf,
    pub port: u16,
    #[serde(default)]
    pub carried: Vec<String>,
    /// Der Einrichtungsbefehl ist durchgelaufen.
    #[serde(default)]
    pub ready: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Stored {
    #[serde(default)]
    projects: BTreeMap<PathBuf, CopySettings>,
    #[serde(default)]
    pub copies: BTreeMap<PathBuf, Record>,
}

#[derive(Debug, Clone)]
pub(super) struct Store {
    file: PathBuf,
}

fn load(file: &Path) -> Stored {
    crate::damaged::read(file).unwrap_or_default()
}

/// Einrichtungsbefehle eines Projekts, für die Vertrauensprüfung.
pub(crate) fn setup_commands(file: &Path, project: &Path) -> Vec<String> {
    load(file)
        .projects
        .get(&real(project))
        .map(|s| command::lines(&s.setup).map(String::from).collect())
        .unwrap_or_default()
}

impl Store {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    fn change<T>(
        &self,
        f: impl FnOnce(&mut Stored) -> Result<T, CopyError>,
    ) -> Result<T, CopyError> {
        with_path_lock(&self.file, || {
            let mut stored: Stored = crate::damaged::read(&self.file)?;
            let result = f(&mut stored)?;
            let json = serde_json::to_vec_pretty(&stored).map_err(io::Error::other)?;
            write_atomic(&self.file, &json)?;
            Ok(result)
        })
    }

    pub fn settings(&self, project: &Path) -> Option<CopySettings> {
        load(&self.file).projects.remove(&project_key(project))
    }

    pub fn save_settings(&self, project: &Path, settings: &CopySettings) -> Result<(), CopyError> {
        self.change(|stored| {
            stored
                .projects
                .insert(project_key(project), settings.clone());
            Ok(())
        })
    }

    pub fn record(&self, path: &Path) -> Option<Record> {
        load(&self.file).copies.remove(&real(path))
    }

    /// Trägt eine Arbeitskopie ein. `make` sieht dabei alle anderen, damit zwei
    /// gleichzeitige Starts nicht denselben Port bekommen.
    pub fn add(
        &self,
        path: &Path,
        make: impl FnOnce(&Stored) -> Result<Record, CopyError>,
    ) -> Result<(), CopyError> {
        self.change(|stored| {
            // Von Hand gelöschte Arbeitskopien halten ihren Port nicht fest.
            stored.copies.retain(|path, _| path.exists());
            let record = make(stored)?;
            stored.copies.insert(real(path), record);
            Ok(())
        })
    }

    pub fn remove(&self, path: &Path) -> Result<(), CopyError> {
        self.change(|stored| {
            // Der Ordner ist vielleicht schon weg, sein Pfad dann nicht mehr
            // auflösbar.
            let parent = path.parent().map(real);
            let gone = parent.zip(path.file_name()).map(|(p, name)| p.join(name));
            stored.copies.remove(&real(path));
            if let Some(gone) = gone {
                stored.copies.remove(&gone);
            }
            Ok(())
        })
    }

    pub fn set_ready(&self, path: &Path, ready: bool) -> Result<(), CopyError> {
        self.change(|stored| {
            if let Some(record) = stored.copies.get_mut(&real(path)) {
                record.ready = ready;
            }
            Ok(())
        })
    }

    pub fn projects(&self) -> BTreeSet<PathBuf> {
        let copies = load(&self.file).copies.into_values();
        copies.map(|c| c.project).collect()
    }

    /// Dateien, die in irgendeiner Arbeitskopie des Projekts liegen.
    pub fn carried(&self, project: &Path) -> Vec<String> {
        load(&self.file)
            .copies
            .into_values()
            .filter(|c| c.project == project)
            .flat_map(|c| c.carried)
            .collect()
    }
}
