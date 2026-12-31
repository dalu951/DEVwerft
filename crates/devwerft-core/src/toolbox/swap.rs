//! Tauscht Ordner und Dateien unter dem Werkzeugordner aus, mit Rückweg
//! (ADR-0118). Das Alte liegt in `vorher`, bis das Neue bewiesen hat, dass es
//! läuft. Stürzt die App dazwischen ab, holt [`recover`] es beim nächsten Start
//! zurück.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::storage::write_atomic;

/// Virenscanner halten neue Dateien unter Windows kurz fest.
const PATIENCE: Duration = Duration::from_secs(10);
const LIST: &str = "liste.json";

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    /// Relativ zum Werkzeugordner.
    place: PathBuf,
    /// Vorher lag dort schon etwas.
    had: bool,
}

/// Nur wer die Sperre hat, tauscht aus: Eine zweite DEVwerft-Fassung nutzt
/// denselben Ordner. `None`, wenn gerade jemand anderes dran ist.
pub(super) fn lock(root: &Path) -> io::Result<Option<File>> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("sperre"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// Legt jedes `(neu, platz)` an seinen Platz und behält es nur, wenn `works`
/// zustimmt. `false` oder ein Fehler: Alles ist wieder wie vorher.
pub(super) fn swap(
    root: &Path,
    moves: &[(PathBuf, PathBuf)],
    works: impl FnOnce() -> bool,
) -> io::Result<bool> {
    // Reste eines früheren Versuchs dürfen nicht überschrieben werden.
    undo(root)?;
    let list = moves
        .iter()
        .map(|(_, place)| {
            Ok(Entry {
                had: place.symlink_metadata().is_ok(),
                place: place
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_path_buf(),
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let aside = aside(root);
    write_atomic(
        &aside.join(LIST),
        &serde_json::to_vec(&list).map_err(io::Error::other)?,
    )?;
    let done = (|| {
        for (index, (fresh, place)) in moves.iter().enumerate() {
            if list[index].had {
                rename(place, &aside.join(index.to_string()))?;
            }
            if let Some(parent) = place.parent() {
                fs::create_dir_all(parent)?;
            }
            rename(fresh, place)?;
        }
        Ok(())
    })();
    if done.is_ok() && works() {
        // Ein einziger Schritt entscheidet: Danach gilt das Neue.
        let gone = tempfile::Builder::new()
            .prefix("weg-")
            .tempdir_in(downloads(root))?;
        if rename(&aside, &gone.path().join("alt")).is_ok() {
            return Ok(true);
        }
    }
    undo(root)?;
    done.map(|()| false)
}

/// Bringt zurück, was ein abgebrochener Austausch beiseitegelegt hat.
pub(super) fn recover(root: &Path) {
    if aside(root).exists()
        && let Ok(Some(_lock)) = lock(root)
    {
        let _ = undo(root);
    }
}

fn undo(root: &Path) -> io::Result<()> {
    let aside = aside(root);
    let list = match fs::read(aside.join(LIST)) {
        Ok(text) => serde_json::from_slice::<Vec<Entry>>(&text).map_err(io::Error::other)?,
        // Ohne Liste wurde noch nichts bewegt.
        Err(err) if err.kind() == io::ErrorKind::NotFound => return remove(&aside),
        Err(err) => return Err(err),
    };
    for (index, entry) in list.iter().enumerate().rev() {
        let place = root.join(&entry.place);
        let old = aside.join(index.to_string());
        if !entry.had {
            remove(&place)?;
        } else if old.symlink_metadata().is_ok() {
            remove(&place)?;
            rename(&old, &place)?;
        }
    }
    remove(&aside)
}

fn aside(root: &Path) -> PathBuf {
    root.join("vorher")
}

pub(super) fn downloads(root: &Path) -> PathBuf {
    root.join("downloads")
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    patient(|| fs::rename(from, to))
}

/// Entfernt einen Ordner, eine Datei oder einen Verweis.
fn remove(path: &Path) -> io::Result<()> {
    patient(|| {
        let result = match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
            Ok(_) => fs::remove_file(path),
            Err(err) => Err(err),
        };
        match result {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    })
}

fn patient(step: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        match step() {
            Err(_) if cfg!(windows) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(300));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Room {
        dir: tempfile::TempDir,
    }

    impl Room {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let room = Self { dir };
            fs::create_dir_all(room.at("downloads")).unwrap();
            for (file, text) in [("a/x", "alt"), ("neu/x", "neu"), ("neu2", "neu")] {
                fs::create_dir_all(room.at(file).parent().unwrap()).unwrap();
                fs::write(room.at(file), text).unwrap();
            }
            room
        }

        fn at(&self, path: &str) -> PathBuf {
            self.dir.path().join(path)
        }

        fn moves(&self) -> [(PathBuf, PathBuf); 2] {
            [
                (self.at("neu"), self.at("a")),
                (self.at("neu2"), self.at("b/y")),
            ]
        }

        fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.at(path)).ok()
        }

        fn is_old(&self) {
            assert_eq!(self.read("a/x").as_deref(), Some("alt"));
            assert_eq!(self.read("b/y"), None);
            assert!(!self.at("vorher").exists());
        }
    }

    #[test]
    fn neues_bleibt_nur_wenn_es_laeuft() {
        let room = Room::new();
        let seen = || room.read("a/x").as_deref() == Some("neu");
        assert!(swap(room.dir.path(), &room.moves(), seen).unwrap());
        assert_eq!(room.read("b/y").as_deref(), Some("neu"));
        assert!(!room.at("vorher").exists());
        assert_eq!(fs::read_dir(room.at("downloads")).unwrap().count(), 0);

        let room = Room::new();
        assert!(!swap(room.dir.path(), &room.moves(), || false).unwrap());
        room.is_old();
    }

    #[test]
    fn scheitert_ein_schritt_bleibt_alles_beim_alten() {
        let room = Room::new();
        fs::remove_file(room.at("neu2")).unwrap();
        assert!(swap(room.dir.path(), &room.moves(), || true).is_err());
        room.is_old();
    }

    /// Der Prozess endet, während das Neue schon liegt oder erst halb.
    #[test]
    fn nach_einem_absturz_kommt_das_alte_zurueck() {
        for half in [false, true] {
            let room = Room::new();
            let entry = |place: &str, had| Entry {
                place: place.into(),
                had,
            };
            let list = [entry("a", true), entry("b/y", false)];
            fs::create_dir_all(room.at("vorher")).unwrap();
            fs::write(
                room.at("vorher/liste.json"),
                serde_json::to_vec(&list).unwrap(),
            )
            .unwrap();
            fs::rename(room.at("a"), room.at("vorher/0")).unwrap();
            if !half {
                fs::rename(room.at("neu"), room.at("a")).unwrap();
                fs::create_dir_all(room.at("b")).unwrap();
                fs::rename(room.at("neu2"), room.at("b/y")).unwrap();
            }
            recover(room.dir.path());
            room.is_old();
        }
    }

    #[test]
    fn eine_zweite_app_stoert_den_austausch_nicht() {
        let room = Room::new();
        let _held = lock(room.dir.path()).unwrap().unwrap();
        assert!(lock(room.dir.path()).unwrap().is_none());
        fs::create_dir_all(room.at("vorher")).unwrap();
        recover(room.dir.path());
        assert!(room.at("vorher").exists());
    }
}
