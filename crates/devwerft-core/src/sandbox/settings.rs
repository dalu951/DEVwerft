//! Einstellungen je Projekt: Schutz an oder aus und zusätzliche Ordner. Ohne
//! Eintrag, oder wenn die Datei unlesbar ist, gilt der volle Schutz.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::net::{NetRules, Target};
use super::policy::{is_broad, is_secret_place};
use crate::storage::{with_path_lock, write_atomic};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraFolder {
    pub path: PathBuf,
    /// Der Agent darf dort auch schreiben.
    #[serde(default)]
    pub write: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSandbox {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub folders: Vec<ExtraFolder>,
    /// Was Agenten im Netz erreichen dürfen (ADR-0090).
    #[serde(default)]
    pub net: NetRules,
}

fn yes() -> bool {
    true
}

impl Default for ProjectSandbox {
    fn default() -> Self {
        Self {
            enabled: true,
            folders: Vec::new(),
            net: NetRules::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("Den Ordner gibt es nicht: {0}")]
    Missing(String),
    #[error("Dieser Ordner umfasst zu viel. Wähle einen Unterordner: {0}")]
    TooBroad(String),
    #[error("In diesem Ordner liegen Zugangsdaten. Er bleibt für Agenten gesperrt: {0}")]
    Secret(String),
    #[error("Das ist keine Adresse, die sich erlauben lässt: {0}")]
    Address(String),
    #[error("Die Einstellungen konnten nicht gespeichert werden: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    projects: BTreeMap<PathBuf, ProjectSandbox>,
}

pub struct SandboxStore {
    file: PathBuf,
    home: PathBuf,
}

impl SandboxStore {
    pub fn new(file: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            home: home.into(),
        }
    }

    /// Legt eine beschädigte Datei beiseite, bevor ein Agent startet.
    pub(crate) fn inspect(file: &Path) -> std::io::Result<()> {
        crate::damaged::read::<Stored>(file).map(drop)
    }

    fn load(&self) -> Stored {
        crate::damaged::read(&self.file).unwrap_or_default()
    }

    /// Einstellung für `project` oder den nächsten übergeordneten Eintrag.
    pub fn get(&self, project: &Path) -> ProjectSandbox {
        let project = real(project);
        let stored = self.load();
        project
            .ancestors()
            .find_map(|dir| stored.projects.get(dir))
            .cloned()
            .unwrap_or_default()
    }

    /// Speichert die Einstellung und liefert sie mit aufgelösten Pfaden.
    pub fn save(
        &self,
        project: &Path,
        settings: &ProjectSandbox,
    ) -> Result<ProjectSandbox, SandboxError> {
        let mut folders: Vec<ExtraFolder> = Vec::new();
        for folder in &settings.folders {
            let shown = folder.path.display().to_string();
            let path = dunce::canonicalize(&folder.path)
                .ok()
                .filter(|p| p.is_absolute() && p.is_dir())
                .ok_or_else(|| SandboxError::Missing(shown.clone()))?;
            if is_broad(&path, &self.home) {
                return Err(SandboxError::TooBroad(shown));
            }
            if is_secret_place(&path, &self.home) {
                return Err(SandboxError::Secret(shown));
            }
            if !folders.iter().any(|f| f.path == path) {
                folders.push(ExtraFolder {
                    path,
                    write: folder.write,
                });
            }
        }
        let mut hosts: Vec<String> = Vec::new();
        for text in &settings.net.hosts {
            let host = Target::parse(text)
                .ok_or_else(|| SandboxError::Address(text.trim().to_string()))?
                .to_string();
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        let saved = ProjectSandbox {
            enabled: settings.enabled,
            folders,
            net: NetRules {
                limited: settings.net.limited,
                hosts,
            },
        };
        with_path_lock(&self.file, || {
            let mut stored: Stored = crate::damaged::read(&self.file)?;
            stored.projects.insert(real(project), saved.clone());
            let json = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
            write_atomic(&self.file, &json)
        })?;
        Ok(saved)
    }
}

fn real(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf, SandboxStore) {
        let dir = tempfile::tempdir().unwrap();
        let home = dunce::canonicalize(dir.path()).unwrap().join("home");
        for sub in ["proj/teil", "daten", ".ssh/keys"] {
            fs::create_dir_all(home.join(sub)).unwrap();
        }
        let store = SandboxStore::new(dir.path().join("sandbox.json"), &home);
        (dir, home, store)
    }

    fn folder(path: PathBuf) -> ProjectSandbox {
        ProjectSandbox {
            enabled: true,
            folders: vec![ExtraFolder { path, write: true }],
            net: NetRules::default(),
        }
    }

    #[test]
    fn schutz_ist_ohne_eintrag_und_bei_kaputter_datei_an() {
        let (dir, home, store) = setup();
        assert_eq!(store.get(&home.join("proj")), ProjectSandbox::default());
        fs::write(dir.path().join("sandbox.json"), "kaputt").unwrap();
        assert!(store.get(&home.join("proj")).enabled);
    }

    #[test]
    fn merkt_sich_einstellungen_auch_fuer_unterordner() {
        let (_dir, home, store) = setup();
        let project = home.join("proj");
        let mut wanted = folder(home.join("daten"));
        wanted.enabled = false;
        wanted.folders.push(wanted.folders[0].clone());
        let saved = store.save(&project, &wanted).unwrap();
        assert_eq!(saved.folders.len(), 1);
        assert_eq!(store.get(&project.join("teil")), saved);
        assert!(store.get(&home.join("daten")).enabled);
    }

    #[test]
    fn erlaubte_ziele_werden_vereinheitlicht_und_geprueft() {
        let (_dir, home, store) = setup();
        let with = |hosts: &[&str]| ProjectSandbox {
            net: NetRules {
                limited: true,
                hosts: hosts.iter().map(|h| h.to_string()).collect(),
            },
            ..Default::default()
        };
        let project = home.join("proj");
        let saved = store
            .save(&project, &with(&["https://Docs.rs/x", "docs.rs"]))
            .unwrap();
        assert_eq!(saved.net.hosts, ["docs.rs"]);
        assert_eq!(store.get(&project), saved);
        assert!(matches!(
            store.save(&project, &with(&["*"])),
            Err(SandboxError::Address(_))
        ));
    }

    #[test]
    fn lehnt_zu_weite_und_geheime_ordner_ab() {
        let (_dir, home, store) = setup();
        let save = |p: PathBuf| store.save(&home.join("proj"), &folder(p)).unwrap_err();
        assert!(matches!(save(home.clone()), SandboxError::TooBroad(_)));
        assert!(matches!(save("/".into()), SandboxError::TooBroad(_)));
        assert!(matches!(
            save(home.join(".ssh/keys")),
            SandboxError::Secret(_)
        ));
        assert!(matches!(save(home.join("fehlt")), SandboxError::Missing(_)));
    }
}
