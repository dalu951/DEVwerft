//! Kopien der Daten eines Produkts (ADR-0069), außerhalb des Projekts und damit
//! außerhalb der Reichweite des Agenten. Eine Datenbank wird über SQLite selbst
//! kopiert, das geht auch, während das Produkt läuft.
//!
//! Der Datenordner stammt von Code, den ein Agent geschrieben hat. Verweise
//! darin werden deshalb nie verfolgt: Sonst holte eine Kopie fremde Dateien ins
//! Projekt.

mod album;
mod folder;
mod sqlite;
pub mod table;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::git::slugify;
pub use album::Album;
pub(crate) use folder::private_dir;
pub use sqlite::in_use;
pub(crate) use sqlite::{entries, tables};

/// Der Datenordner der Bausteine (ADR-0064).
pub const DATA: &str = "data";
/// Die Datenbank darin.
pub const DATABASE: &str = "app.sqlite";
/// Kopien, die das Produkt selbst vor Umstellungen anlegt.
pub const OWN_BACKUPS: &str = "backups";

/// So viele Kopien bleiben je Projekt, festgehaltene nicht mitgezählt.
const KEEP: usize = 30;
/// Ab dieser Größe fallen ältere Kopien früher weg.
const MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// So viele bleiben unabhängig von der Größe.
const KEEP_ALWAYS: usize = 3;
const META: &str = "kopie.json";

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("Die Daten ließen sich nicht kopieren: {0}")]
    Io(#[from] io::Error),
    #[error("Die Datenbank ließ sich nicht kopieren: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Die Datenbank ist gerade gesperrt. Beende das Produkt und versuche es noch einmal.")]
    Busy,
    #[error("Der Datenordner ist ein Verweis auf einen anderen Ort.")]
    Link,
    #[error("Diese Kopie gibt es nicht mehr.")]
    Missing,
}

/// Welche Umstellungen eine Datenbank hinter sich hat: Datei und Prüfsumme.
pub type Migrations = BTreeMap<String, String>;

/// Eine Kopie, wie sie im Verzeichnis steht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    pub id: String,
    /// Unix-Zeit in Sekunden.
    pub at: i64,
    /// Prüfsumme über alle Dateien.
    pub digest: String,
    pub bytes: u64,
    /// Einträge der Menschen, ohne Konten und Anmeldungen. `None`, wenn sich
    /// die Datenbank nicht lesen lässt.
    pub entries: Option<u64>,
    /// `None`, wenn das Produkt seine Umstellungen nicht festhält.
    pub migrations: Option<Migrations>,
    /// Gehört zu einem gemerkten Stand und bleibt beim Aufräumen (ADR-0130).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

/// Die Kopien eines Projekts.
#[derive(Debug, Clone)]
pub struct Vault {
    dir: PathBuf,
}

impl Vault {
    /// `folder` ist der gemeinsame Ordner aller Projekte.
    pub fn new(folder: &Path, project: &Path) -> Self {
        let name = project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let digest = folder::hex(project.to_string_lossy().as_bytes());
        Self {
            dir: folder.join(format!("{}-{}", slugify(&name), &digest[..10])),
        }
    }

    /// Kopien vom eigenen Server (ADR-0165). Sie stehen für sich, denn dort trägt jemand
    /// anderes ein als beim Ausprobieren auf dem Rechner.
    pub fn of_server(folder: &Path, project: &Path) -> Self {
        Self::new(&folder.join("server"), project)
    }

    /// Die kleinen Startbilder der Stände. Sie liegen neben den Kopien und damit
    /// ebenso außerhalb der Reichweite des Agenten.
    pub fn album(&self) -> Album {
        Album::new(self.dir.join("bilder"))
    }

    /// Alle Kopien, die neueste zuerst.
    pub fn list(&self) -> Vec<Copy> {
        let mut copies: Vec<Copy> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let text = fs::read_to_string(e.path().join(META)).ok()?;
                let copy: Copy = serde_json::from_str(&text).ok()?;
                (e.file_name().to_str() == Some(copy.id.as_str())).then_some(copy)
            })
            .collect();
        copies.sort_by(|a, b| b.id.cmp(&a.id));
        copies
    }

    /// Kopiert den Datenordner. Hat sich seit der letzten Kopie nichts geändert,
    /// kommt diese zurück. `None`, wenn es keine Daten gibt.
    pub fn keep(&self, data: &Path) -> Result<Option<Copy>, VaultError> {
        crate::storage::with_path_lock(&self.dir, || self.keep_now(data, None))
    }

    /// Nimmt eine Kopie auf, die schon um `at` entstand, etwa auf dem Server.
    pub fn take_in(&self, data: &Path, at: i64) -> Result<Option<Copy>, VaultError> {
        crate::storage::with_path_lock(&self.dir, || self.keep_now(data, Some(at)))
    }

    fn write(&self, copy: &Copy) -> Result<(), VaultError> {
        let text = serde_json::to_vec_pretty(copy).map_err(io::Error::from)?;
        crate::storage::write_atomic(&self.dir.join(&copy.id).join(META), &text)?;
        Ok(())
    }

    fn keep_now(&self, data: &Path, at: Option<i64>) -> Result<Option<Copy>, VaultError> {
        match data.symlink_metadata() {
            Ok(meta) if meta.is_symlink() => return Err(VaultError::Link),
            Ok(meta) if meta.is_dir() => {}
            _ => return Ok(None),
        }
        folder::private_dir(&self.dir)?;
        let work = tempfile::Builder::new()
            .prefix(".neu-")
            .tempdir_in(&self.dir)?;
        let place = work.path().join(DATA);
        let taken = folder::copy(data, &place, &[OWN_BACKUPS])?;
        if taken.files == 0 {
            return Ok(None);
        }
        let copies = self.list();
        if let Some(last) = copies.first().filter(|c| c.digest == taken.digest) {
            let mut last = last.clone();
            if let Some(at) = at.filter(|at| *at != last.at) {
                last.at = at;
                self.write(&last)?;
            }
            return Ok(Some(last));
        }
        let now = chrono::Utc::now();
        // Die Kennung sortiert nach Zeit, auch wenn die Uhr zurückgestellt wurde.
        let newest = copies.first().and_then(|c| c.id.parse::<i64>().ok());
        let id = now.timestamp_millis().max(newest.unwrap_or(0) + 1);
        let found = sqlite::look(&place.join(DATABASE));
        let copy = Copy {
            id: format!("{id:015}"),
            at: at.unwrap_or_else(|| now.timestamp()),
            digest: taken.digest,
            bytes: taken.bytes,
            entries: found.as_ref().map(|f| f.entries),
            migrations: found.and_then(|f| f.migrations),
            held: false,
        };
        let text = serde_json::to_string_pretty(&copy).map_err(io::Error::from)?;
        fs::write(work.path().join(META), text)?;
        fs::rename(work.keep(), self.dir.join(&copy.id))?;
        self.tidy();
        Ok(Some(copy))
    }

    /// Hält genau diese Kopien fest, alle anderen unterliegen wieder dem Aufräumen.
    pub fn hold(&self, ids: &[&str]) -> Result<(), VaultError> {
        crate::storage::with_path_lock(&self.dir, || {
            for mut copy in self.list() {
                let held = ids.contains(&copy.id.as_str());
                if held != copy.held {
                    copy.held = held;
                    self.write(&copy)?;
                }
            }
            Ok(())
        })
    }

    /// Legt eine Kopie nach `dest`. Den Ordner darf es noch nicht geben.
    pub fn lay_out(&self, id: &str, dest: &Path) -> Result<(), VaultError> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(VaultError::Missing);
        }
        let from = self.dir.join(id).join(DATA);
        if !from.is_dir() {
            return Err(VaultError::Missing);
        }
        folder::copy(&from, dest, &[])?;
        Ok(())
    }

    /// Wo die Kopien dieses Projekts liegen.
    pub fn folder(&self) -> &Path {
        &self.dir
    }

    /// Kopien, die ein Mensch löschen darf, um Platz zu schaffen: weder
    /// festgehalten noch unter den neuesten, und für die Form ihrer Datenbank
    /// bleibt eine neuere (ADR-0148).
    pub fn spare(&self) -> Vec<Copy> {
        let mut copies = self.list();
        copies.retain(|c| !c.held);
        (KEEP_ALWAYS..copies.len())
            .filter(|&i| has_successor(&copies, i))
            .map(|i| copies[i].clone())
            .collect()
    }

    /// Löscht, was [`Vault::spare`] nennt, und gibt den Platz davon zurück.
    pub fn thin(&self) -> Result<u64, VaultError> {
        crate::storage::with_path_lock(&self.dir, || {
            let mut freed = 0;
            for copy in self.spare() {
                fs::remove_dir_all(self.dir.join(&copy.id))?;
                freed += copy.bytes;
            }
            Ok(freed)
        })
    }

    /// Löscht alle Kopien dieses Projekts, festgehaltene nicht.
    pub fn clear(&self) -> Result<(), VaultError> {
        crate::storage::with_path_lock(&self.dir, || {
            for copy in self.list().iter().filter(|copy| !copy.held) {
                fs::remove_dir_all(self.dir.join(&copy.id))?;
            }
            Ok(())
        })
    }

    /// Entfernt alte Kopien. Zuerst gehen solche, für deren Form der Datenbank es
    /// eine neuere gibt. So bleibt auch zu weit zurückliegenden Ständen eine.
    fn tidy(&self) {
        let mut copies = self.list();
        copies.retain(|c| !c.held);
        while copies.len() > KEEP_ALWAYS
            && (copies.len() > KEEP || copies.iter().map(|c| c.bytes).sum::<u64>() > MAX_BYTES)
        {
            let spare = (KEEP_ALWAYS..copies.len())
                .rev()
                .find(|&i| has_successor(&copies, i))
                .unwrap_or(copies.len() - 1);
            let old = copies.remove(spare);
            if fs::remove_dir_all(self.dir.join(&old.id)).is_err() {
                break;
            }
        }
    }
}

/// Gibt es eine neuere Kopie, deren Datenbank dieselbe Form hat?
fn has_successor(copies: &[Copy], i: usize) -> bool {
    copies[..i]
        .iter()
        .any(|c| c.migrations == copies[i].migrations)
}

/// Kopiert den Datenordner nach `dest`, den es noch nicht geben darf, ohne die Kopie im
/// Verzeichnis zu führen. `false`, wenn es keine Daten gibt.
pub fn copy_to(data: &Path, dest: &Path) -> Result<bool, VaultError> {
    match data.symlink_metadata() {
        Ok(meta) if meta.is_symlink() => Err(VaultError::Link),
        Ok(meta) if meta.is_dir() => Ok(folder::copy(data, dest, &[OWN_BACKUPS])?.files > 0),
        _ => Ok(false),
    }
}

/// Was gerade im Datenordner steht, ohne Kopie.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Now {
    pub entries: Option<u64>,
    pub migrations: Option<Migrations>,
}

/// `None`, wenn es keine Daten gibt.
pub fn now(data: &Path) -> Option<Now> {
    let real = data.symlink_metadata().is_ok_and(|m| m.is_dir());
    if !real || folder::is_empty(data, &[OWN_BACKUPS]) {
        return None;
    }
    let found = sqlite::look(&data.join(DATABASE));
    Some(Now {
        entries: found.as_ref().map(|f| f.entries),
        migrations: found.and_then(|f| f.migrations),
    })
}
