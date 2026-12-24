//! Probeordner für Paketwerkzeuge, die beim Auflösen Code des Projekts oder
//! fremder Pakete ausführen können (ADR-0084): uv, Poetry, Composer, Bundler
//! und Yarn. Sie sehen nur eine Kopie, laufen abgeschottet, und zurück kommen
//! allein die Sperrdateien.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::refresh::lock_files;
use crate::care::deps::DepsError;
use crate::care::ecosystem::{Project, SKIP};
use crate::git::overlooked;
use crate::storage::write_atomic;

/// Größere Dateien braucht keine Paketverwaltung zum Auflösen.
const MAX_FILE: u64 = 1024 * 1024;
/// Eigener Ordner der Werkzeuge in der Kopie, etwa für Zwischenspeicher.
pub(super) const TOOLS: &str = ".devwerft-werkzeug";

pub(in crate::care) struct Probe {
    _temp: TempDir,
    root: PathBuf,
    origin: PathBuf,
    /// Ordner des Projekts in der Kopie.
    pub dir: PathBuf,
}

fn failed(path: &Path, err: impl std::fmt::Display) -> DepsError {
    DepsError::Tool {
        tool: path.display().to_string(),
        message: err.to_string(),
    }
}

impl Probe {
    /// Kopiert, was Git nicht ignoriert oder trotzdem kennt. Verweise bleiben weg, sie könnten aus
    /// dem Projekt hinausführen.
    pub fn new(root: &Path, project: &Project) -> Result<Self, DepsError> {
        let temp = tempfile::Builder::new()
            .prefix("devwerft-pakete-")
            .tempdir()
            .map_err(|err| failed(root, err))?;
        let copy = dunce::canonicalize(temp.path())
            .map_err(|err| failed(root, err))?
            .join("projekt");
        let origin = root.join(&project.dir);
        let dir = copy.join(&project.dir);
        fs::create_dir_all(&dir).map_err(|err| failed(&dir, err))?;

        let walk = ignore::WalkBuilder::new(root)
            .hidden(false)
            .parents(false)
            .ignore(false)
            .git_global(false)
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                e.depth() == 0
                    || !e.file_type().is_some_and(|t| t.is_dir())
                    || !(SKIP.contains(&name.as_ref())
                        // Zwischenspeicher von Yarn mit den Paketen selbst.
                        || (matches!(name.as_ref(), "cache" | "unplugged")
                            && e.path().parent().is_some_and(|p| p.ends_with(".yarn"))))
            })
            .build();
        let mut files: BTreeSet<PathBuf> = walk
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
            .map(|e| e.into_path())
            .collect();
        let skip = [SKIP, &["cache", "unplugged"]].concat();
        // Versionierte Umgebungsdateien braucht kein Paketwerkzeug.
        files.extend(overlooked(root, &files, &skip).into_iter().filter(|file| {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            !name.starts_with(".env")
        }));
        for file in files {
            // Yarn 2 und neuer liegt oft selbst im Projekt.
            let release = file
                .parent()
                .is_some_and(|p| p.ends_with(".yarn/releases") || p.ends_with(".yarn/plugins"));
            let small = file.metadata().is_ok_and(|m| m.len() <= MAX_FILE);
            if small || release {
                let Ok(rel) = file.strip_prefix(root) else {
                    continue;
                };
                bring(&file, &copy.join(rel))?;
            }
        }
        for file in lock_files(&origin) {
            let name = file.file_name().unwrap_or_default();
            if file.symlink_metadata().is_ok_and(|m| m.is_file()) {
                bring(&file, &dir.join(name))?;
            }
        }
        let tools = dir.join(TOOLS);
        fs::create_dir_all(&tools).map_err(|err| failed(&tools, err))?;
        Ok(Self {
            _temp: temp,
            root: copy,
            origin,
            dir,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Übernimmt geänderte Sperrdateien ins Projekt. Neue entstehen dabei nicht.
    pub fn adopt(&self) -> Result<(), DepsError> {
        for file in lock_files(&self.origin) {
            let name = file.file_name().unwrap_or_default();
            let copy = self.dir.join(name);
            // Ein untergeschobener Verweis brächte sonst fremden Inhalt hinein.
            if !copy.symlink_metadata().is_ok_and(|m| m.is_file()) {
                continue;
            }
            let new = fs::read(&copy).map_err(|err| failed(&copy, err))?;
            if fs::read(&file).is_ok_and(|old| old != new) {
                write_atomic(&file, &new).map_err(|err| failed(&file, err))?;
            }
        }
        Ok(())
    }
}

fn bring(from: &Path, to: &Path) -> Result<(), DepsError> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|err| failed(parent, err))?;
    }
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|err| failed(from, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::ecosystem::Ecosystem;

    #[test]
    fn kopiert_ohne_ignoriertes_und_bringt_nur_sperrdateien_zurueck() {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().join("p");
        let write = |file: &str, text: &str| {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        fs::create_dir_all(root.join(".git")).unwrap();
        write(".gitignore", ".env\nuv.lock\n");
        write(".env", "GEHEIM=1");
        write("app/pyproject.toml", "alt");
        write("app/uv.lock", "alt");
        write("lib/README.md", "x");
        write(".yarn/releases/yarn.cjs", "x");
        write(".yarn/cache/a.zip", "x");
        write("node_modules/a/index.js", "x");
        let project = Project {
            ecosystem: Ecosystem::Python,
            dir: "app".into(),
        };

        let probe = Probe::new(&root, &project).unwrap();
        let has = |file: &str| probe.root().join(file).exists();
        assert!(has("app/pyproject.toml") && has("lib/README.md"));
        assert!(has("app/uv.lock"), "auch wenn Git sie ignoriert");
        assert!(has(".yarn/releases/yarn.cjs"));
        assert!(!has(".env") && !has(".yarn/cache") && !has("node_modules"));

        for file in ["pyproject.toml", "uv.lock", "poetry.lock", "neu.txt"] {
            fs::write(probe.dir.join(file), "neu").unwrap();
        }
        probe.adopt().unwrap();
        let read = |file: &str| fs::read_to_string(root.join("app").join(file));
        assert_eq!(read("uv.lock").unwrap(), "neu");
        assert_eq!(read("pyproject.toml").unwrap(), "alt");
        assert!(read("poetry.lock").is_err() && read("neu.txt").is_err());
    }

    #[test]
    fn versioniertes_kommt_mit_auch_wenn_git_es_ausschliesst() {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().join("p");
        let write = |file: &str| {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        };
        write("gen/teil/pyproject.toml");
        write("gen/.env");
        fs::write(root.join(".gitignore"), "gen/\n").unwrap();
        crate::git::track_all(&root);
        write("gen/lokal.txt");
        let project = Project {
            ecosystem: Ecosystem::Python,
            dir: String::new(),
        };
        let probe = Probe::new(&root, &project).unwrap();
        let has = |file: &str| probe.root().join(file).exists();
        assert!(has("gen/teil/pyproject.toml"));
        assert!(!has("gen/.env") && !has("gen/lokal.txt"));
    }
}
