//! Beschädigte Zustandsdateien (ADR-0105). Ein Bereich öffnet sich auch dann,
//! wenn seine Datei nicht mehr lesbar ist: Der alte Inhalt kommt vorher in den
//! Ordner `beschaedigt` daneben, die App meldet es und beginnt neu.
//!
//! Die Datei selbst bleibt liegen, bis der Bereich das nächste Mal speichert.
//! So geht nichts verloren, wenn zwei Teile der App sie gleichzeitig lesen.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::storage::write_atomic;

/// Ordner neben der Datei, noch nicht bestätigt.
pub const FOLDER: &str = "beschaedigt";
/// Darin: was der Mensch bestätigt hat.
const SEEN: &str = "gesehen";

/// Ohne den Inhalt dieser Dateien arbeiten Agenten ohne Grenze, mit einem
/// anderen Modell oder ohne Netzregeln. Bis zur Bestätigung startet keiner.
const HALTING: [&str; 3] = ["budget.json", "models.json", "sandbox.json"];

/// Eine beiseitegelegte Datei, die der Mensch noch nicht bestätigt hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Damaged {
    /// Name der ursprünglichen Datei.
    pub name: String,
    /// Wo der alte Inhalt jetzt liegt.
    pub copy: PathBuf,
    /// Wann die beschädigte Datei zuletzt geschrieben wurde, in Sekunden.
    pub at: i64,
    /// Bis zur Bestätigung startet kein Agent.
    pub halts: bool,
}

/// Liest eine Zustandsdatei. Fehlt sie, gilt der leere Stand. Ist sie
/// beschädigt, ebenso, aber erst, wenn ihr Inhalt beiseiteliegt. Gelingt das
/// nicht oder lässt sie sich gar nicht lesen, ist das ein Fehler.
pub fn read<T: DeserializeOwned + Default>(file: &Path) -> io::Result<T> {
    // Vor dem Lesen, damit der Name nie zu einem neueren Inhalt gehört.
    let changed = std::fs::metadata(file).and_then(|m| m.modified());
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(err) => return Err(err),
    };
    let err = match serde_json::from_slice(&bytes) {
        Ok(state) => return Ok(state),
        Err(err) => err,
    };
    let millis = changed?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    if keep(file, millis, &bytes)? {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        // Nur die Stelle: Die Meldung selbst kann Inhalte nennen.
        crate::diagnostics::fault(
            "Beschädigte Datei beiseitegelegt",
            format!("{name}, Zeile {}, Spalte {}", err.line(), err.column()),
        );
    }
    Ok(T::default())
}

/// Hebt den Inhalt einmal je Stand der Datei auf. `false`, wenn er schon liegt.
fn keep(file: &Path, millis: u128, bytes: &[u8]) -> io::Result<bool> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let folder = file.with_file_name(FOLDER);
    let kept = format!("{millis}-{name}");
    if folder.join(&kept).exists() || folder.join(SEEN).join(&kept).exists() {
        return Ok(false);
    }
    write_atomic(&folder.join(kept), bytes)?;
    Ok(true)
}

/// Alles Unbestätigte neben den Dateien in `dirs`, das Neueste zuerst.
pub fn list(dirs: &[PathBuf]) -> Vec<Damaged> {
    let mut found: Vec<Damaged> = dirs
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir.join(FOLDER)).ok())
        .flat_map(|entries| entries.flatten())
        .filter_map(|entry| {
            let kept = entry.file_name().into_string().ok()?;
            let (millis, name) = kept.split_once('-')?;
            Some(Damaged {
                at: millis.parse::<i64>().ok()? / 1000,
                name: name.to_string(),
                copy: entry.path(),
                halts: HALTING.contains(&name),
            })
        })
        .collect();
    found.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.copy.cmp(&b.copy)));
    // Unter Windows und macOS sind Konfig- und Datenordner derselbe.
    found.dedup_by(|a, b| a.copy == b.copy);
    found
}

/// Wo die App neben Git etwas zum Projekt in `root` ablegt, auch für seine
/// Arbeitskopien. Leer, wenn es kein Git-Repository ist.
pub fn in_project(root: &Path) -> Vec<PathBuf> {
    let Ok(repo) = git2::Repository::discover(root) else {
        return Vec::new();
    };
    let common = repo.commondir();
    let copies = std::fs::read_dir(common.join("worktrees"));
    let copies = copies.into_iter().flatten().flatten().map(|e| e.path());
    std::iter::once(common.to_path_buf())
        .chain(copies)
        .map(|dir| dir.join("devwerft"))
        .collect()
}

/// Der Mensch hat `copies` gesehen. Die Dateien bleiben, gemeldet werden sie
/// nicht mehr. Was inzwischen dazukam, bleibt offen.
pub fn confirm(dirs: &[PathBuf], copies: &[PathBuf]) -> io::Result<()> {
    for item in list(dirs).iter().filter(|d| copies.contains(&d.copy)) {
        let (Some(folder), Some(name)) = (item.copy.parent(), item.copy.file_name()) else {
            continue;
        };
        std::fs::create_dir_all(folder.join(SEEN))?;
        std::fs::rename(&item.copy, folder.join(SEEN).join(name))?;
    }
    Ok(())
}

/// Wartet in `dir` eine Datei auf Bestätigung, ohne die kein Agent starten darf?
pub fn halts(dir: &Path) -> bool {
    list(&[dir.to_path_buf()]).iter().any(|d| d.halts)
}
