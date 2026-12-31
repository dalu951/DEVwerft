//! Fremde Ordner und ZIP-Dateien in einen leeren Ordner bringen. Es entstehen
//! nur gewöhnliche Dateien unterhalb des Ziels, nie Verknüpfungen.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

use super::TakeoverError;

/// Erzeugtes, Beiwerk des Betriebssystems und Git: Dessen Einstellungen und
/// Hooks sind Code und kämen sonst ungefragt mit.
const LEAVE: [&str; 12] = [
    ".git",
    "node_modules",
    ".next",
    ".turbo",
    ".svelte-kit",
    ".output",
    ".venv",
    "__pycache__",
    "__MACOSX",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
];

/// Bis hierher wird übernommen. Gezählt wird, was wirklich ankommt, nicht was
/// ein Archiv über sich behauptet.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub files: usize,
    pub bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            files: 50_000,
            bytes: 1024 * 1024 * 1024,
        }
    }
}

/// Windows und macOS unterscheiden Groß und Klein nicht, Windows übergeht dazu
/// Punkte und Leerzeichen am Ende und kennt `.git` auch als `git~1`.
fn stays(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']);
    name.eq_ignore_ascii_case("git~1") || LEAVE.iter().any(|leave| name.eq_ignore_ascii_case(leave))
}

struct Load {
    left: Limits,
}

impl Load {
    /// `false`, wenn damit eine Grenze überschritten wäre.
    fn put(&mut self, mut from: impl Read, to: &Path) -> io::Result<bool> {
        if self.left.files == 0 {
            return Ok(false);
        }
        self.left.files -= 1;
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = File::create(to)?;
        // Ein Byte mehr verrät, dass die Grenze überschritten wäre.
        let size = io::copy(&mut (&mut from).take(self.left.bytes + 1), &mut file)?;
        let fits = size <= self.left.bytes;
        self.left.bytes = self.left.bytes.saturating_sub(size);
        Ok(fits)
    }
}

pub(super) fn copy(from: &Path, to: &Path, limits: Limits) -> Result<(), TakeoverError> {
    let mut load = Load { left: limits };
    let mut open = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((from, to)) = open.pop() {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name();
            if stays(&name.to_string_lossy()) {
                continue;
            }
            // Verknüpfungen könnten auf fremde Dateien zeigen.
            let kind = entry.file_type()?;
            let target = to.join(&name);
            if kind.is_dir() {
                open.push((entry.path(), target));
            } else if kind.is_file() && !load.put(File::open(entry.path())?, &target)? {
                return Err(TakeoverError::TooBig);
            }
        }
    }
    Ok(())
}

pub(super) fn unzip(archive: &Path, to: &Path, limits: Limits) -> Result<(), TakeoverError> {
    let file = BufReader::new(File::open(archive)?);
    let mut zip = zip::ZipArchive::new(file).map_err(|_| TakeoverError::BrokenZip)?;
    // Erst alle Namen, dann die erste Datei: ganz oder gar nicht.
    let mut wanted: Vec<(usize, PathBuf)> = Vec::new();
    for nr in 0..zip.len() {
        let entry = zip.by_index_raw(nr).map_err(|_| TakeoverError::BrokenZip)?;
        let name = entry.name().map_err(|_| TakeoverError::BrokenZip)?;
        let path = inside(&name)?;
        if entry.encrypted() {
            return Err(TakeoverError::Locked);
        }
        let left = path
            .components()
            .any(|part| stays(&part.as_os_str().to_string_lossy()));
        if left || entry.is_dir() || entry.is_symlink() {
            continue;
        }
        wanted.push((nr, path));
    }
    if wanted.len() > limits.files {
        return Err(TakeoverError::TooBig);
    }
    let mut load = Load { left: limits };
    for (nr, path) in wanted {
        let entry = zip.by_index(nr).map_err(|_| TakeoverError::BrokenZip)?;
        match load.put(entry, &to.join(path)) {
            Ok(true) => {}
            Ok(false) => return Err(TakeoverError::TooBig),
            // Falsche Prüfsumme oder mittendrin zu Ende.
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::InvalidData
                        | io::ErrorKind::InvalidInput
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::Other
                ) =>
            {
                return Err(TakeoverError::BrokenZip);
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

/// Der Pfad aus dem Archiv, wenn er im Zielordner bleibt. Unabhängig vom
/// Betriebssystem: Was unter Windows ausbräche, gilt auch unter Linux nicht.
fn inside(name: &str) -> Result<PathBuf, TakeoverError> {
    let escapes = || TakeoverError::Escapes(name.chars().take(80).collect());
    let plain = name.replace('\\', "/");
    if plain.starts_with('/') || plain.contains([':', '\0']) {
        return Err(escapes());
    }
    let mut path = PathBuf::new();
    for part in plain.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(escapes()),
            part => path.push(part),
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_bleibt_in_jeder_schreibweise_zurueck() {
        for name in [".git", ".GIT", ".Git.", ".git ", "GIT~1", "node_modules"] {
            assert!(stays(name), "{name}");
        }
        for name in [".gitignore", ".github", "git", "git~10"] {
            assert!(!stays(name), "{name}");
        }
    }

    #[test]
    fn nur_pfade_im_eigenen_ordner() {
        assert_eq!(inside("a/./b.txt").unwrap(), Path::new("a").join("b.txt"));
        for bad in [
            "../x",
            "a/../../x",
            "a\\..\\..\\x",
            "/etc/passwd",
            "\\\\server\\x",
            "C:\\x",
            "a:strom",
            "x\0y",
        ] {
            assert!(
                matches!(inside(bad), Err(TakeoverError::Escapes(_))),
                "{bad}"
            );
        }
    }
}
