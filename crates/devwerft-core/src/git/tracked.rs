//! Versionierte Dateien für alle Suchen im Projekt (ADR-0096). `.gitignore` gilt
//! nur für Dateien, die Git noch nicht kennt. Wer Ordner nach diesen Regeln
//! durchgeht, übersieht sonst, was trotzdem im Repository steht.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{GitError, Repo};

/// Alle vorhandenen versionierten Dateien unterhalb von `root`, auch in geholten
/// Submodulen, relativ und mit `/` getrennt. Ohne Repository ist die Liste leer.
pub(crate) fn tracked_below(root: &Path) -> Result<Vec<String>, GitError> {
    collect(root, |_| true, false)
}

/// Versionierte Dateien, die ein Gang nach den Regeln aus `.gitignore` nicht
/// erreicht hat. `seen` sind seine Funde, als Pfade unterhalb von `root`. Ordner,
/// die so heißen wie in `skip`, bleiben weg.
pub(crate) fn overlooked(root: &Path, seen: &BTreeSet<PathBuf>, skip: &[&str]) -> Vec<PathBuf> {
    let wanted = |path: &str| {
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        !dir.split('/').any(|part| skip.contains(&part)) && !seen.contains(&root.join(path))
    };
    collect(root, wanted, true)
        .unwrap_or_default()
        .into_iter()
        .map(|path| root.join(path))
        .collect()
}

/// Welche dieser Einträge von `dir` versioniert sind oder Versioniertes enthalten.
pub(crate) fn tracked_entries(dir: &Path, names: &[String]) -> BTreeSet<String> {
    let Some((repo, prefix)) = Repo::open(dir).ok().and_then(|repo| {
        let prefix = place_in(&repo, dir)?;
        Some((repo, prefix))
    }) else {
        return BTreeSet::new();
    };
    names
        .iter()
        .filter(|name| repo.tracks(&format!("{prefix}{name}")))
        .cloned()
        .collect()
}

/// Mit `ignored_only` nur Dateien, die eine Ausschlussregel trifft.
fn collect(
    root: &Path,
    wanted: impl Fn(&str) -> bool,
    ignored_only: bool,
) -> Result<Vec<String>, GitError> {
    let mut found = Vec::new();
    // Ordner, und ob schon das Projekt darüber sie ausschließt.
    let mut open = vec![(String::new(), false)];
    while let Some((at, above)) = open.pop() {
        let dir = root.join(&at);
        let Ok(repo) = Repo::open(&dir) else {
            continue;
        };
        let Some(prefix) = place_in(&repo, &dir) else {
            continue;
        };
        // Ein nicht geholtes Submodul führt nur zurück zum Projekt darüber.
        if !at.is_empty() && !prefix.is_empty() {
            continue;
        }
        for file in repo.tracked_files()? {
            let Some(inner) = file.strip_prefix(&prefix) else {
                continue;
            };
            let path = format!("{at}{inner}");
            if !wanted(&path) {
                continue;
            }
            let Ok(meta) = root.join(&path).symlink_metadata() else {
                continue;
            };
            let ignored = ignored_only && (above || repo.excludes(&file));
            if meta.is_dir() {
                open.push((format!("{path}/"), ignored));
            } else if meta.is_file() && (ignored || !ignored_only) {
                found.push(path);
            }
        }
    }
    Ok(found)
}

/// Lage von `dir` in seinem Repository: leer oder mit `/` am Ende.
fn place_in(repo: &Repo, dir: &Path) -> Option<String> {
    let top = dunce::canonicalize(repo.info().ok()?.root).ok()?;
    let dir = dunce::canonicalize(dir).ok()?;
    let parts = dir.strip_prefix(top).ok()?.components();
    Some(
        parts
            .map(|part| format!("{}/", part.as_os_str().to_string_lossy()))
            .collect(),
    )
}

/// Nimmt alles in `root` in den Index auf, auch Ausgeschlossenes.
#[cfg(test)]
pub(crate) fn track_all(root: &Path) {
    for args in [&["init", "-q"][..], &["add", "-A", "-f"]] {
        let mut git = std::process::Command::new("git");
        let out = git.current_dir(root).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}");
    }
}
