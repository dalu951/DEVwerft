//! Probe des Rückwegs (ADR-0132): Eine Sicherung wird in einem Probeordner
//! zurückgespielt und Datei für Datei verglichen. Sonst fiele erst im Ernstfall
//! auf, dass sie beschädigt ist.

use std::path::Path;

use super::command::{git, out_of_space, run};
use super::sealed::{unpack_all, work_dir};
use super::stand::{SavedProject, Stand, compare, lock_of, read_stands, rebuild};
use super::{BackupError, Key};
use crate::models::local::free_space;
use crate::storage::with_path_lock;

/// Mindestens so viel Platz soll neben der Probe frei bleiben.
const RESERVE: u64 = 500 * 1024 * 1024;

/// Prüft alle Stände auf Vollständigkeit und spielt den neuesten zurück. Vom
/// Probeordner in `work` bleibt nichts. [`BackupError::Damaged`] heißt: Auf
/// diese Sicherung ist kein Verlass.
pub fn rehearse(
    saved: &SavedProject,
    key: Option<&Key>,
    work: &Path,
) -> Result<Stand, BackupError> {
    // Gepackt ist ein Projekt oft nur halb so groß.
    let needed = saved.bytes.saturating_mul(3).saturating_add(RESERVE);
    if free_space(work).is_some_and(|free| free < needed) {
        return Err(BackupError::NoRoom);
    }
    let work = work_dir(work)?;
    with_path_lock(&lock_of(&saved.dir), || {
        let bare = match (saved.encrypted, key) {
            (false, _) => saved.dir.clone(),
            (true, None) => return Err(BackupError::Locked),
            (true, Some(key)) => {
                let bare = work.path().join("stand.git");
                unpack_all(&saved.dir, key, &bare)?;
                bare
            }
        };
        try_out(&bare, work.path()).map_err(|e| judge(e, &saved.dir))
    })
}

fn try_out(bare: &Path, work: &Path) -> Result<Stand, BackupError> {
    check(bare)?;
    let (time, meta) = read_stands(bare)?.pop().ok_or(BackupError::UnknownStand)?;
    let root = work.join("projekt");
    std::fs::create_dir(&root)?;
    rebuild(bare, time, &meta, &root)?;
    compare(bare, time, &meta, &root, &work.join("vergleich.index"))?;
    Ok(super::stand::public(time, &meta))
}

/// Scheitert git an der Sicherung selbst, ist sie beschädigt. Ein volles
/// Laufwerk oder ein abgezogenes sagt nichts über sie.
fn judge(err: BackupError, dir: &Path) -> BackupError {
    let folder = dir.parent().unwrap_or(dir);
    match err {
        BackupError::FolderMissing(_) => err,
        _ if !folder.is_dir() => BackupError::FolderMissing(folder.display().to_string()),
        BackupError::Git(text) if !super::command::is_out_of_space(&text) => {
            BackupError::Damaged(text)
        }
        err => err,
    }
}

/// Lässt git jedes Objekt nachrechnen. Eigenheiten alter Commits, die git nur
/// bemängelt, zählen nicht: Sie sind im Projekt genauso.
pub(super) fn check(bare: &Path) -> Result<(), BackupError> {
    /// Objekte fehlen oder ein Pack ist kaputt.
    const UNREACHABLE_OR_PACK: i32 = 2 | 4;
    let out = run(
        git(bare, Some(bare), None).args(["fsck", "--full", "--no-dangling", "--no-progress"]),
        None,
    )?;
    let text = format!("{}\n{}", out.stderr, out.stdout);
    if out_of_space(&text) {
        return out.ok().map(|_| ());
    }
    let bad = text.lines().find(|line| {
        !line.starts_with("error in ")
            && !line.starts_with("warning in ")
            && ["corrupt", "missing ", "mismatch", "broken link", "invalid"]
                .iter()
                .any(|word| line.contains(word))
    });
    match (bad, out.code) {
        (Some(line), _) => Err(BackupError::Damaged(line.trim().to_string())),
        (None, Some(code)) if code < 128 && code & UNREACHABLE_OR_PACK == 0 => Ok(()),
        _ => out
            .ok()
            .map(|_| ())
            .map_err(|e| BackupError::Damaged(e.to_string())),
    }
}
