//! Dateien eines Projekts für Dateibaum, Editor und Projektsuche (ADR-0020).
//!
//! Alle Pfade sind relativ zum Projektordner und mit `/` getrennt. Jeder Zugriff
//! wird gegen den Projektordner geprüft, auch über symbolische Links hinweg, und
//! nichts wird in `.git` geschrieben.

mod error;
mod replace;
mod search;
mod tree;

use std::fs;
use std::hash::Hasher;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use serde::Serialize;

pub use error::FilesError;
pub use replace::{ReplaceFileResult, ReplaceOptions, ReplaceResult};
pub use search::{SearchFile, SearchHit, SearchOptions, SearchResult};
pub use tree::Entry;

/// Größte Datei, die der Editor öffnet.
pub const MAX_EDIT_BYTES: u64 = 4 * 1024 * 1024;
/// Größtes Bild für die sichere Bildvorschau (5 MiB).
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;

/// Bildvorschau als Data-URI-Bausteine.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImagePreview {
    pub path: String,
    pub mime: String,
    pub base64: String,
    pub size: u64,
}

/// Inhalt einer Datei für den Editor.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FileContent {
    pub path: String,
    /// Text der Datei; leer, wenn sie binär oder zu groß ist.
    pub text: String,
    pub binary: bool,
    pub too_large: bool,
    pub size: u64,
    /// Kennung des Stands auf der Platte, für das Speichern ohne Überschreiben fremder Änderungen.
    pub version: String,
}

/// Zugriff auf die Dateien eines Projektordners.
pub struct ProjectFiles {
    root: PathBuf,
}

impl ProjectFiles {
    pub fn open(root: &Path) -> Result<Self, FilesError> {
        let root = root
            .canonicalize()
            .map_err(|_| FilesError::NoRoot(root.display().to_string()))?;
        if !root.is_dir() {
            return Err(FilesError::NoRoot(root.display().to_string()));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Einträge eines Ordners (leer = Projektordner), Ordner zuerst.
    pub fn list(&self, dir: &str) -> Result<Vec<Entry>, FilesError> {
        let path = self.resolve(dir)?;
        if !path.is_dir() {
            return Err(FilesError::NotFound(dir.to_string()));
        }
        tree::list(&self.root, &path)
    }

    /// Alle Dateien des Projekts ohne ignorierte, für das schnelle Öffnen.
    pub fn all_files(&self, limit: usize) -> Vec<String> {
        tree::all_files(&self.root, limit)
    }

    pub fn read(&self, file: &str) -> Result<FileContent, FilesError> {
        let path = self.resolve(file)?;
        if !path.is_file() {
            return Err(FilesError::NotFound(file.to_string()));
        }
        let size = fs::metadata(&path)?.len();
        if size > MAX_EDIT_BYTES {
            return Ok(FileContent {
                path: file.to_string(),
                text: String::new(),
                binary: false,
                too_large: true,
                size,
                version: version_of_meta(&path)?,
            });
        }
        let bytes = fs::read(&path)?;
        let version = version_of(&bytes);
        let (text, binary) = match String::from_utf8(bytes) {
            Ok(text) if !text.contains('\0') => (text, false),
            _ => (String::new(), true),
        };
        Ok(FileContent {
            path: file.to_string(),
            text,
            binary,
            too_large: false,
            size,
            version,
        })
    }

    /// Aktueller Stand auf der Platte, ohne den Inhalt zu übertragen.
    pub fn version(&self, file: &str) -> Result<Option<String>, FilesError> {
        let path = self.resolve(file)?;
        if !path.is_file() {
            return Ok(None);
        }
        if fs::metadata(&path)?.len() > MAX_EDIT_BYTES {
            return version_of_meta(&path).map(Some);
        }
        Ok(Some(version_of(&fs::read(&path)?)))
    }

    /// Speichert eine Datei. Mit `expected` wird nur geschrieben, wenn die Datei
    /// noch auf diesem Stand ist; sonst hat jemand (z. B. ein Agent) sie geändert.
    pub fn write(
        &self,
        file: &str,
        text: &str,
        expected: Option<&str>,
    ) -> Result<String, FilesError> {
        let path = self.resolve_writable(file)?;
        if path.is_dir() {
            return Err(FilesError::InvalidPath(file.to_string()));
        }
        if let Some(expected) = expected {
            let current = if path.is_file() {
                Some(version_of(&fs::read(&path)?))
            } else {
                None
            };
            if current.as_deref() != Some(expected) {
                return Err(FilesError::ChangedOnDisk(file.to_string()));
            }
        }
        write_atomic(&path, text.as_bytes())?;
        Ok(version_of(text.as_bytes()))
    }

    pub fn create_file(&self, file: &str) -> Result<(), FilesError> {
        let path = self.resolve_writable(file)?;
        if path.exists() {
            return Err(FilesError::AlreadyExists(file.to_string()));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::File::create_new(&path)?;
        Ok(())
    }

    pub fn create_dir(&self, dir: &str) -> Result<(), FilesError> {
        let path = self.resolve_writable(dir)?;
        if path.exists() {
            return Err(FilesError::AlreadyExists(dir.to_string()));
        }
        fs::create_dir_all(&path)?;
        Ok(())
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), FilesError> {
        let source = self.resolve_writable(from)?;
        let target = self.resolve_writable(to)?;
        if !source.exists() {
            return Err(FilesError::NotFound(from.to_string()));
        }
        if target.exists() {
            return Err(FilesError::AlreadyExists(to.to_string()));
        }
        if target.starts_with(&source) {
            return Err(FilesError::InvalidPath(to.to_string()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(source, target)?;
        Ok(())
    }

    /// Löscht eine Datei, einen Symlink (ohne dem Ziel zu folgen) oder einen Ordner samt Inhalt.
    /// Der Projektordner selbst bleibt erhalten.
    pub fn delete(&self, path: &str) -> Result<(), FilesError> {
        let clean = clean_relative(path)?;
        if clean.as_os_str().is_empty() {
            return Err(FilesError::InvalidPath(path.to_string()));
        }
        if contains_git_dir(&clean) {
            return Err(FilesError::InvalidPath(path.to_string()));
        }
        let joined = self.root.join(&clean);
        let parent = joined
            .parent()
            .ok_or_else(|| FilesError::InvalidPath(path.to_string()))?;
        let real_parent = parent
            .canonicalize()
            .map_err(|_| FilesError::OutsideProject(path.to_string()))?;
        if !real_parent.starts_with(&self.root) {
            return Err(FilesError::OutsideProject(path.to_string()));
        }
        let inside_parent = real_parent.strip_prefix(&self.root).unwrap_or(&real_parent);
        if contains_git_dir(inside_parent) {
            return Err(FilesError::InvalidPath(path.to_string()));
        }
        let name = joined
            .file_name()
            .ok_or_else(|| FilesError::InvalidPath(path.to_string()))?;
        let target = real_parent.join(name);
        if target == self.root {
            return Err(FilesError::InvalidPath(path.to_string()));
        }
        let meta =
            fs::symlink_metadata(&target).map_err(|_| FilesError::NotFound(path.to_string()))?;
        if meta.file_type().is_symlink() {
            fs::remove_file(&target)?;
        } else if meta.is_dir() {
            fs::remove_dir_all(&target)?;
        } else {
            fs::remove_file(&target)?;
        }
        Ok(())
    }

    pub fn search(&self, options: &SearchOptions) -> Result<SearchResult, FilesError> {
        search::search(&self.root, options)
    }

    /// Liest ein Bild aus der festen Allowlist bis maximal [`MAX_IMAGE_BYTES`] als Base64.
    pub fn read_image(&self, file: &str) -> Result<ImagePreview, FilesError> {
        let path = self.resolve(file)?;
        if !path.is_file() {
            return Err(FilesError::NotFound(file.to_string()));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let mime = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "ico" => "image/x-icon",
            "svg" => "image/svg+xml",
            _ => {
                return Err(FilesError::InvalidPath(format!(
                    "Kein unterstütztes Bildformat: {file}"
                )));
            }
        };
        let size = fs::metadata(&path)?.len();
        if size > MAX_IMAGE_BYTES {
            return Err(FilesError::InvalidPath(format!(
                "Das Bild ist größer als 5 MB: {file}"
            )));
        }
        let bytes = fs::read(&path)?;
        Ok(ImagePreview {
            path: file.to_string(),
            mime: mime.to_string(),
            base64: BASE64.encode(bytes),
            size,
        })
    }

    /// Macht aus einem relativen Pfad einen geprüften Pfad im Projekt.
    fn resolve(&self, rel: &str) -> Result<PathBuf, FilesError> {
        let clean = clean_relative(rel)?;
        let joined = self.root.join(&clean);
        // Den tiefsten vorhandenen Vorfahren auflösen, damit auch Links geprüft werden.
        let mut existing = joined.as_path();
        let mut rest = Vec::new();
        while !existing.exists() && fs::symlink_metadata(existing).is_err() {
            rest.push(existing.file_name().map(PathBuf::from).unwrap_or_default());
            existing = existing
                .parent()
                .ok_or_else(|| FilesError::InvalidPath(rel.to_string()))?;
        }
        let mut real = existing
            .canonicalize()
            .map_err(|_| FilesError::OutsideProject(rel.to_string()))?;
        if !real.starts_with(&self.root) {
            return Err(FilesError::OutsideProject(rel.to_string()));
        }
        for part in rest.into_iter().rev() {
            real.push(part);
        }
        Ok(real)
    }

    /// Wie `resolve`, verbietet aber Änderungen in `.git` (groß-/kleinschreibungsunabhängig).
    fn resolve_writable(&self, rel: &str) -> Result<PathBuf, FilesError> {
        let path = self.resolve(rel)?;
        let inside = path.strip_prefix(&self.root).unwrap_or(&path);
        if contains_git_dir(inside) {
            return Err(FilesError::InvalidPath(rel.to_string()));
        }
        Ok(path)
    }
}

fn contains_git_dir(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".git"))
}

/// Prüft einen relativen Pfad: keine absoluten Pfade, kein `..`.
fn clean_relative(rel: &str) -> Result<PathBuf, FilesError> {
    let rel = rel.trim_end_matches('/');
    let mut clean = PathBuf::new();
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            _ => return Err(FilesError::InvalidPath(rel.to_string())),
        }
    }
    Ok(clean)
}

/// Relativer Pfad mit `/`, wie ihn die Oberfläche benutzt.
pub(crate) fn to_rel(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// Stabile Kennung eines Inhalts (FNV-1a, 64 Bit); reicht zum Erkennen von Änderungen.
fn version_of(bytes: &[u8]) -> String {
    let mut hasher = Fnv::default();
    hasher.write(bytes);
    format!("{:016x}-{}", hasher.finish(), bytes.len())
}

fn version_of_meta(path: &Path) -> Result<String, FilesError> {
    let meta = fs::metadata(path)?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or_default();
    Ok(format!("m{modified}-{}", meta.len()))
}

struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// Schreibt erst in eine Nachbardatei und benennt dann um, damit nie eine halbe Datei entsteht.
/// Rechte einer vorhandenen Datei bleiben erhalten.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), FilesError> {
    let parent = path
        .parent()
        .ok_or_else(|| FilesError::InvalidPath(path.display().to_string()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = parent.join(format!(".{name}.devwerft-{}", std::process::id()));
    fs::write(&temp, bytes)?;
    if let Ok(meta) = fs::metadata(path) {
        let _ = fs::set_permissions(&temp, meta.permissions());
    }
    fs::rename(&temp, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })?;
    Ok(())
}

/// Liest höchstens die ersten Bytes und sagt, ob die Datei binär aussieht.
pub(crate) fn looks_binary(path: &Path) -> bool {
    let mut buffer = [0u8; 8000];
    let Ok(mut file) = fs::File::open(path) else {
        return true;
    };
    let read = file.read(&mut buffer).unwrap_or(0);
    buffer[..read].contains(&0)
}

#[cfg(test)]
mod tests;
