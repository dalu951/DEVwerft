//! Gemeinsame Hilfen für atomares, kollisionsfreies Schreiben, Pfad-Locking
//! und begrenzte Subprozess-Ausgaben.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tempfile::NamedTempFile;

/// So lange wartet das Schreiben unter Windows darauf, dass niemand mehr in der
/// alten Datei liest.
const PATIENCE: Duration = Duration::from_secs(3);

/// Schreibt `bytes` atomar in `path` über eine eindeutige Nachbardatei im
/// selben Verzeichnis. Rechte einer vorhandenen Datei bleiben erhalten.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;

    let existing_perms = std::fs::metadata(path).ok().map(|m| m.permissions());
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    if let Some(perms) = existing_perms {
        let _ = std::fs::set_permissions(temp.path(), perms);
    }
    replace(temp, path)
}

/// Windows ersetzt keine Datei, die gerade jemand offen hat, etwa ein anderer
/// Thread oder ein Virenscanner. Das dauert nur Augenblicke.
fn replace(mut temp: NamedTempFile, path: &Path) -> io::Result<()> {
    let since = Instant::now();
    loop {
        let Err(failed) = temp.persist(path) else {
            return Ok(());
        };
        if !(cfg!(windows) && in_use(&failed.error) && since.elapsed() < PATIENCE) {
            return Err(failed.error);
        }
        temp = failed.file;
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Benennt einen fertigen Ordner um. Unter Windows wartet das wie [`replace`]
/// kurz, falls darin gerade noch jemand liest.
pub(crate) fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    let since = Instant::now();
    loop {
        match std::fs::rename(from, to) {
            Err(err) if cfg!(windows) && in_use(&err) && since.elapsed() < PATIENCE => {
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

fn in_use(err: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION`
    const SHARED: i32 = 32;
    err.kind() == io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(SHARED)
}

/// Führt `f` exklusiv für diesen Dateipfad aus (verhindert Lost-Update-Races
/// zwischen parallelen `load -> modify -> save`-Zyklen).
pub fn with_path_lock<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = lock_key(path);
    let entry = {
        let mut map = LOCKS
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.entry(key).or_default().clone()
    };
    let _guard = entry.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

/// Derselbe Schlüssel, ob es die Datei schon gibt oder nicht: Aufgelöst wird nur
/// der tiefste Ordner, den es gibt. Ein erstes Schreiben ändert den Schlüssel
/// sonst mitten in der Sperre, und ein zweites kommt daneben hinein.
fn lock_key(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let resolved = path.ancestors().skip(1).find_map(|dir| {
        let rest = path.strip_prefix(dir).ok()?;
        Some(dir.canonicalize().ok()?.join(rest))
    });
    resolved.unwrap_or(path)
}

/// Liest `reader` vollständig leer (damit das Kindprogramm nie an einer vollen
/// Pipe hängen bleibt), speichert aber höchstens `max_bytes` Bytes.
pub fn read_capped(mut reader: impl Read, max_bytes: usize) -> String {
    let mut kept = Vec::new();
    let mut buf = [0u8; 8192];
    let mut truncated = false;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if kept.len() < max_bytes {
                    let take = (max_bytes - kept.len()).min(n);
                    kept.extend_from_slice(&buf[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let mut text = String::from_utf8_lossy(&kept).into_owned();
    if truncated {
        text.push_str("\n… [Ausgabe gekürzt]");
    }
    text
}

/// Wie [`read_capped`], behält aber Anfang und Ende: Bei Tests und Builds
/// stehen die ersten Fehler oben und das Ergebnis unten.
pub fn read_ends(mut reader: impl Read, max_bytes: usize) -> String {
    let half = max_bytes / 2;
    let mut head = Vec::new();
    let mut tail: std::collections::VecDeque<u8> = std::collections::VecDeque::new();
    let mut dropped = false;
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = (half - head.len()).min(n);
                head.extend_from_slice(&buf[..take]);
                tail.extend(&buf[take..n]);
                if tail.len() > half {
                    tail.drain(..tail.len() - half);
                    dropped = true;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if dropped {
        head.extend_from_slice("\n… [Ausgabe gekürzt]\n".as_bytes());
    }
    head.extend(tail);
    String::from_utf8_lossy(&head).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schreibt_atomar_und_erhaelt_inhalt_ohne_tmp_reste() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub/data.json");
        write_atomic(&file, br#"{"v":1}"#).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"v":1}"#);
        write_atomic(&file, br#"{"v":2}"#).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"v":2}"#);
        let entries: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn schreibt_auch_waehrend_jemand_liest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data.json");
        write_atomic(&file, b"alt").unwrap();
        let reader = std::fs::File::open(&file).unwrap();
        std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                drop(reader);
            });
            write_atomic(&file, b"neu").unwrap();
        });
        assert_eq!(std::fs::read(&file).unwrap(), b"neu");
    }

    #[test]
    fn path_lock_verhindert_verlorene_updates() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("counter.txt");
        write_atomic(&file, b"0").unwrap();
        std::thread::scope(|s| {
            for _ in 0..8 {
                let p = file.clone();
                s.spawn(move || {
                    for _ in 0..25 {
                        with_path_lock(&p, || {
                            let cur: u32 = std::fs::read_to_string(&p).unwrap().parse().unwrap();
                            write_atomic(&p, (cur + 1).to_string().as_bytes()).unwrap();
                        });
                    }
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "200");
    }

    /// Wer eine Datei gerade erst anlegt, sperrt auch die, die sie danach schon
    /// vorfinden.
    fn holds_while_creating(file: &Path) {
        let entered = std::sync::atomic::AtomicBool::new(false);
        let order = std::sync::atomic::Ordering::SeqCst;
        std::thread::scope(|s| {
            with_path_lock(file, || {
                write_atomic(file, b"erster").unwrap();
                s.spawn(|| with_path_lock(file, || entered.store(true, order)));
                std::thread::sleep(std::time::Duration::from_millis(200));
                assert!(!entered.load(order), "Sperre galt nicht für {file:?}");
            });
        });
        assert!(entered.load(order));
    }

    #[test]
    fn path_lock_gilt_auch_beim_ersten_schreiben() {
        let dir = tempfile::tempdir().unwrap();
        // Unter Windows und macOS weicht schon dieser Pfad vom aufgelösten ab.
        holds_while_creating(&dir.path().join("neu.json"));
        holds_while_creating(&dir.path().join("neuer/ordner/neu.json"));
    }

    #[cfg(unix)]
    #[test]
    fn path_lock_gilt_beim_ersten_schreiben_ueber_einen_link() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("echt")).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path().join("echt"), &link).unwrap();
        holds_while_creating(&link.join("neu.json"));
        holds_while_creating(&link.join("neuer/ordner/neu.json"));
    }

    #[test]
    fn read_ends_behaelt_anfang_und_ende() {
        let data = format!("Anfang{}Ende", "x".repeat(50_000));
        let out = read_ends(data.as_bytes(), 1_000);
        assert!(out.starts_with("Anfang") && out.ends_with("Ende"));
        assert!(out.contains("Ausgabe gekürzt") && out.len() < 1_100);
        assert_eq!(read_ends("kürzer".as_bytes(), 1_000), "kürzer");
        assert_eq!(read_ends(data.as_bytes(), usize::MAX), data);
    }

    #[test]
    fn read_capped_begrenzt_speicher_und_leert_rest() {
        let data = "a".repeat(20_000);
        let out = read_capped(data.as_bytes(), 128);
        assert!(out.starts_with(&"a".repeat(128)));
        assert!(out.contains("Ausgabe gekürzt"));
        assert!(out.len() < 200);
    }
}
