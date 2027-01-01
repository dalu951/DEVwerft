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
pub(crate) fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Grenzen gegen verschachtelte oder übergroße Datenordner.
const MAX_DEPTH: usize = 32;
const MAX_FILES: usize = 10_000;
const MAX_COPY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Limits {
    max_depth: usize,
    max_files: usize,
    max_bytes: u64,
}

const DEFAULT_LIMITS: Limits = Limits {
    max_depth: MAX_DEPTH,
    max_files: MAX_FILES,
    max_bytes: MAX_COPY_BYTES,
};

fn open_regular_nofollow(path: &Path) -> io::Result<File> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(io::Error::other("Kein regulärer Dateieintrag."));
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path)
}

fn no_symlink_below(root: &Path, rel: &Path) -> Result<(), VaultError> {
    let mut current = root.to_path_buf();
    for component in rel.components() {
        match component {
            std::path::Component::Normal(part) => {
                current.push(part);
                let meta = fs::symlink_metadata(&current)?;
                if meta.file_type().is_symlink() {
                    return Err(VaultError::Link);
                }
            }
            std::path::Component::CurDir => {}
            _ => return Err(VaultError::Link),
        }
    }
    Ok(())
}

/// Alle echten Dateien unter `root`, sortiert. Verweise und Sonderdateien fehlen.
fn files(root: &Path, skip: &[&str], limits: Limits) -> io::Result<Vec<PathBuf>> {
    let root_meta = fs::symlink_metadata(root)?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(io::Error::other("Der Datenordner ist kein echter Ordner."));
    }
    let mut found = Vec::new();
    let mut todo = vec![(PathBuf::new(), 0usize)];
    while let Some((dir, depth)) = todo.pop() {
        if depth > limits.max_depth {
            return Err(io::Error::other(
                "Der Datenordner ist zu tief verschachtelt.",
            ));
        }
        for entry in fs::read_dir(root.join(&dir))? {
            let entry = entry?;
            let name = entry.file_name();
            if dir.as_os_str().is_empty() && skip.iter().any(|s| name == *s) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if depth >= limits.max_depth {
                    return Err(io::Error::other(
                        "Der Datenordner ist zu tief verschachtelt.",
                    ));
                }
                todo.push((dir.join(name), depth + 1));
            } else if kind.is_file() {
                if found.len() >= limits.max_files {
                    return Err(io::Error::other(
                        "Der Datenordner enthält zu viele Dateien.",
                    ));
                }
                found.push(dir.join(name));
            }
        }
    }
    found.sort();
    Ok(found)
}

pub(super) fn is_empty(root: &Path, skip: &[&str]) -> bool {
    files(root, skip, DEFAULT_LIMITS).is_ok_and(|f| f.is_empty())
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
    copy_with_limits(from, to, skip, DEFAULT_LIMITS)
}

fn copy_with_limits(
    from: &Path,
    to: &Path,
    skip: &[&str],
    limits: Limits,
) -> Result<Taken, VaultError> {
    let from_meta = fs::symlink_metadata(from)?;
    if from_meta.file_type().is_symlink() {
        return Err(VaultError::Link);
    }
    if !from_meta.is_dir() {
        return Err(VaultError::Io(io::Error::other(
            "Der Datenordner ist kein echter Ordner.",
        )));
    }
    let root_real = from.canonicalize()?;
    private_dir(to)?;
    let mut hash = Sha256::new();
    let mut taken = Taken {
        files: 0,
        bytes: 0,
        digest: String::new(),
    };
    for file in files(from, skip, limits)? {
        if companion(from, &file) {
            continue;
        }
        no_symlink_below(from, &file)?;
        let (source, dest) = (from.join(&file), to.join(&file));
        let source_real = source.canonicalize()?;
        if !source_real.starts_with(&root_real) {
            return Err(VaultError::Link);
        }
        if let Some(parent) = dest.parent() {
            private_dir(parent)?;
        }
        let remaining = limits.max_bytes.saturating_sub(taken.bytes);
        if sqlite::is_database(&source) {
            if source.symlink_metadata()?.len() > remaining {
                return Err(VaultError::Io(io::Error::other(
                    "Der Datenordner ist zu groß für eine Kopie.",
                )));
            }
            sqlite::copy(&source, &dest)?;
        } else {
            let mut input = open_regular_nofollow(&source)?.take(remaining.saturating_add(1));
            let mut output = File::create_new(&dest)?;
            let copied = io::copy(&mut input, &mut output)?;
            if copied > remaining {
                return Err(VaultError::Io(io::Error::other(
                    "Der Datenordner ist zu groß für eine Kopie.",
                )));
            }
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
            taken.bytes = taken.bytes.saturating_add(n as u64);
            if taken.bytes > limits.max_bytes {
                return Err(VaultError::Io(io::Error::other(
                    "Der Datenordner ist zu groß für eine Kopie.",
                )));
            }
        }
        hash.update(content.finalize());
        taken.files += 1;
    }
    taken.digest = encode(&hash.finalize());
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lehnt_zu_tiefe_und_zu_grosse_ordner_ab() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let deep = src.join("a/b/c");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("x.bin"), vec![1u8; 64]).unwrap();

        let shallow = Limits {
            max_depth: 1,
            max_files: 10,
            max_bytes: 1024,
        };
        assert!(copy_with_limits(&src, &dir.path().join("out1"), &[], shallow).is_err());

        let tiny = Limits {
            max_depth: 10,
            max_files: 10,
            max_bytes: 32,
        };
        assert!(copy_with_limits(&src, &dir.path().join("out2"), &[], tiny).is_err());

        let one_file = Limits {
            max_depth: 10,
            max_files: 0,
            max_bytes: 1024,
        };
        assert!(copy_with_limits(&src, &dir.path().join("out3"), &[], one_file).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn lehnt_verweis_im_unterordner_ab() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, src.join("link")).unwrap();
        assert!(matches!(
            no_symlink_below(&src, Path::new("link/secret.txt")),
            Err(VaultError::Link)
        ));
        let taken = copy(&src, &dir.path().join("out"), &[]).unwrap();
        assert_eq!(taken.files, 0);
    }
}
