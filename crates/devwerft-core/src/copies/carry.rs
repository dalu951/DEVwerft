//! Dateien mitnehmen, die Git nicht mitbringt, etwa `.env`.

use std::fs;
use std::io;
use std::path::{Component, Path};

use serde::Serialize;

use super::CopyError;
use crate::git::Repo;

/// Gedacht sind Einstellungen, keine Datenberge.
const MAX_BYTES: u64 = 25 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// Es gibt sie im Projekt nicht mehr.
    Missing,
    /// Der Basis-Branch bringt sie schon mit.
    Tracked,
    /// Sie führt aus dem Ordner heraus oder ist keine einfache Datei.
    Unsafe,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub path: String,
    pub reason: SkipReason,
}

/// Prüft eine Angabe des Nutzers und liefert sie mit `/` getrennt.
pub(super) fn check(repo: &Repo, root: &Path, path: &str) -> Result<String, CopyError> {
    let clean = pick(root, path)?;
    if repo.tracks(&clean) {
        return Err(CopyError::Tracked(path.trim().to_string()));
    }
    Ok(clean)
}

/// Wie [`check`], für jede Datei im Projekt, auch eine versionierte.
pub(crate) fn pick(root: &Path, path: &str) -> Result<String, CopyError> {
    let shown = path.trim().to_string();
    let clean = normal(&shown).ok_or_else(|| CopyError::NotAFile(shown.clone()))?;
    let file = root.join(&clean);
    if file.symlink_metadata().is_err() {
        return Err(CopyError::FileMissing(shown));
    }
    let Some(size) = plain_size(root, &file) else {
        return Err(CopyError::NotAFile(shown));
    };
    if size > MAX_BYTES {
        return Err(CopyError::TooLarge(shown));
    }
    Ok(clean)
}

/// Relativer Pfad ohne Umwege. Alles unter `.git` bleibt tabu.
fn normal(path: &str) -> Option<String> {
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };
    let mut parts = Vec::new();
    for part in Path::new(&path).components() {
        match part {
            Component::CurDir => {}
            Component::Normal(name) => {
                let name = name.to_str()?;
                if name.eq_ignore_ascii_case(".git") || name.chars().any(char::is_control) {
                    return None;
                }
                parts.push(name);
            }
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn is_git_component(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy()
        .trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(".git")
}

fn inside_not_git(real_root: &Path, candidate: &Path) -> bool {
    let Ok(rel) = candidate.strip_prefix(real_root) else {
        return false;
    };
    !rel.components().any(|c| match c {
        Component::Normal(name) => is_git_component(name),
        _ => true,
    })
}

/// Größe, wenn `file` eine gewöhnliche Datei ist, die wirklich unter `root`
/// liegt und nicht nach `.git` zeigt.
fn plain_size(root: &Path, file: &Path) -> Option<u64> {
    let real_root = root.canonicalize().ok()?;
    let real = file.canonicalize().ok()?;
    if !inside_not_git(&real_root, &real) {
        return None;
    }
    let meta = real.metadata().ok()?;
    meta.is_file().then_some(meta.len())
}

/// Kopiert `paths` von `from` nach `to`. Was dort schon liegt, bleibt.
pub(super) fn copy(from: &Path, to: &Path, paths: &[String]) -> Result<Vec<Skipped>, CopyError> {
    let mut skipped = Vec::new();
    for path in paths {
        let mut skip = |reason| {
            skipped.push(Skipped {
                path: path.clone(),
                reason,
            });
        };
        if normal(path).is_none() {
            skip(SkipReason::Unsafe);
            continue;
        }
        let (source, target) = (from.join(path), to.join(path));
        if source.symlink_metadata().is_err() {
            skip(SkipReason::Missing);
        } else if target.symlink_metadata().is_ok() {
            skip(SkipReason::Tracked);
        } else if plain_size(from, &source).is_none() || !make_parent(to, &target)? {
            skip(SkipReason::Unsafe);
        } else {
            fs::copy(&source, &target)?;
        }
    }
    Ok(skipped)
}

/// Legt `paths` aus `from` in `to` ab und ersetzt, was dort schon liegt.
/// `false`, wenn eine Datei fehlt oder nach draußen führen würde.
pub(crate) fn replace(from: &Path, to: &Path, paths: &[String]) -> io::Result<bool> {
    for path in paths {
        if normal(path).is_none() {
            return Ok(false);
        }
        let (source, target) = (from.join(path), to.join(path));
        if plain_size(from, &source).is_none() || !make_parent(to, &target)? {
            return Ok(false);
        }
        // Erst entfernen: Durch einen Verweis hindurch träfe es sein Ziel.
        match target.symlink_metadata() {
            Ok(meta) if meta.is_dir() => return Ok(false),
            Ok(_) => fs::remove_file(&target)?,
            Err(_) => {}
        }
        fs::copy(&source, &target)?;
    }
    Ok(true)
}

/// Legt die Ordner über `target` an. `false`, wenn ein Verweis im Projekt sie
/// aus der Arbeitskopie oder nach `.git` führt.
fn make_parent(root: &Path, target: &Path) -> io::Result<bool> {
    let real_root = root.canonicalize()?;
    let parent = target.parent().unwrap_or(root);
    let existing = parent
        .ancestors()
        .find(|dir| dir.symlink_metadata().is_ok())
        .unwrap_or(root);
    let inside = |dir: &Path| {
        dir.canonicalize()
            .is_ok_and(|dir| dir.is_dir() && inside_not_git(&real_root, &dir))
    };
    if !inside(existing) {
        return Ok(false);
    }
    fs::create_dir_all(parent)?;
    Ok(inside(parent))
}

/// Dateien, die das Projekt zum Laufen braucht, aber absichtlich nicht in Git hat.
pub(super) fn suggest(repo: &Repo, root: &Path) -> Vec<String> {
    repo.outside_git()
        .unwrap_or_default()
        .into_iter()
        .filter(|path| is_local_config(path))
        .filter(|path| check(repo, root, path).is_ok())
        .collect()
}

fn is_local_config(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let template = ["example", "sample", "template", "dist"]
        .iter()
        .any(|part| name.ends_with(part));
    let env = name == ".env" || name.starts_with(".env.");
    !template
        && (env
            || matches!(
                name.as_str(),
                ".dev.vars" | "local.properties" | "local.settings.json"
            ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_pfade_im_projekt() {
        assert_eq!(normal("./app/.env").as_deref(), Some("app/.env"));
        for bad in [
            "",
            ".",
            "../x",
            "/etc/passwd",
            ".git/config",
            "a/.GIT/x",
            "a\nb",
        ] {
            assert_eq!(normal(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn vorlagen_sind_keine_eigenen_einstellungen() {
        for yes in [".env", "web/.env.local", ".dev.vars"] {
            assert!(is_local_config(yes), "{yes}");
        }
        for no in [".env.example", "env", ".environment", "notizen.txt"] {
            assert!(!is_local_config(no), "{no}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn lehnt_symlinks_auf_git_und_nach_aussen_ab() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(from.path().join(".git")).unwrap();
        fs::write(from.path().join(".git/config"), "secret").unwrap();
        fs::write(outside.path().join("ext.env"), "secret").unwrap();
        fs::create_dir_all(to.path().join(".git")).unwrap();
        std::os::unix::fs::symlink(from.path().join(".git/config"), from.path().join("git.env"))
            .unwrap();
        std::os::unix::fs::symlink(outside.path().join("ext.env"), from.path().join("ext.env"))
            .unwrap();
        std::os::unix::fs::symlink(to.path().join(".git"), to.path().join("sub")).unwrap();
        fs::create_dir_all(from.path().join("sub")).unwrap();
        fs::write(from.path().join("sub/.env"), "x=1").unwrap();
        fs::write(from.path().join(".env"), "ok=1").unwrap();

        let skipped = copy(
            from.path(),
            to.path(),
            &[
                "git.env".into(),
                "ext.env".into(),
                "sub/.env".into(),
                ".env".into(),
            ],
        )
        .unwrap();
        assert_eq!(skipped.len(), 3);
        assert!(skipped.iter().all(|s| s.reason == SkipReason::Unsafe));
        assert!(to.path().join(".env").is_file());
        assert!(!to.path().join(".git/.env").exists());
    }
}
