//! Einen Datenordner kopieren: Datenbanken über SQLite, alles andere als Datei.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{VaultError, sqlite};

pub(super) struct Taken {
    pub files: usize,
    pub bytes: u64,
    pub digest: String,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    encode(&Sha256::digest(bytes))
}

fn encode(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Ein Ordner, in den nur der eigene Benutzer sehen darf.
pub(super) fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Alle echten Dateien unter `root`, sortiert. Verweise und Sonderdateien fehlen.
fn files(root: &Path, skip: &[&str]) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut todo = vec![PathBuf::new()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(root.join(&dir))? {
            let entry = entry?;
            let name = entry.file_name();
            if dir.as_os_str().is_empty() && skip.iter().any(|s| name == *s) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                todo.push(dir.join(name));
            } else if kind.is_file() {
                found.push(dir.join(name));
            }
        }
    }
    found.sort();
    Ok(found)
}

pub(super) fn is_empty(root: &Path, skip: &[&str]) -> bool {
    files(root, skip).is_ok_and(|f| f.is_empty())
}

/// Nebendateien einer Datenbank. Ihr Inhalt steckt schon in deren Kopie.
fn companion(root: &Path, file: &Path) -> bool {
    let Some(name) = file.to_str() else {
        return false;
    };
    ["-wal", "-shm", "-journal"].iter().any(|end| {
        name.strip_suffix(end)
            .is_some_and(|main| sqlite::is_database(&root.join(main)))
    })
}

/// Kopiert `from` nach `to`. Einträge aus `skip` direkt darin bleiben weg.
pub(super) fn copy(from: &Path, to: &Path, skip: &[&str]) -> Result<Taken, VaultError> {
    private_dir(to)?;
    let mut hash = Sha256::new();
    let mut taken = Taken {
        files: 0,
        bytes: 0,
        digest: String::new(),
    };
    for file in files(from, skip)? {
        if companion(from, &file) {
            continue;
        }
        let (source, dest) = (from.join(&file), to.join(&file));
        if let Some(parent) = dest.parent() {
            private_dir(parent)?;
        }
        if sqlite::is_database(&source) {
            sqlite::copy(&source, &dest)?;
        } else {
            fs::copy(&source, &dest)?;
        }
        hash.update(file.to_string_lossy().as_bytes());
        hash.update([0]);
        let mut reader = File::open(&dest)?;
        let mut content = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            content.update(&buffer[..n]);
            taken.bytes += n as u64;
        }
        hash.update(content.finalize());
        taken.files += 1;
    }
    taken.digest = encode(&hash.finalize());
    Ok(taken)
}
