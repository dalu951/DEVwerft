//! Gemeinsame Hilfen für atomares, kollisionsfreies Schreiben, Pfad-Locking
//! und begrenzte Subprozess-Ausgaben.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use tempfile::NamedTempFile;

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
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// Führt `f` exklusiv für diesen Dateipfad aus (verhindert Lost-Update-Races
/// zwischen parallelen `load -> modify -> save`-Zyklen).
pub fn with_path_lock<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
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
