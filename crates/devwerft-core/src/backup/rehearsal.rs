//! Probe des Rückwegs (ADR-0132): Eine Sicherung wird in einem Probeordner
//! zurückgespielt und Datei für Datei verglichen. Sonst fiele erst im Ernstfall
//! auf, dass sie beschädigt ist.

use std::path::Path;

use super::command::{git, out_of_space, run};
use super::sealed::{unpack_all, work_dir};
use super::stand::{SavedProject, Stand, compare, count_stands, lock_of, read_stands, rebuild};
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
    let mut stands = read_stands(bare)?;
    // Unlesbare oder manipulierte Stand-Beschreibungen dürfen nie still durchrutschen.
    if stands.len() != count_stands(bare)? {
        return Err(BackupError::Damaged(
            "Mindestens eine Stand-Beschreibung ist nicht lesbar.".into(),
        ));
    }
    let (time, meta) = stands.pop().ok_or(BackupError::UnknownStand)?;
    let root = work.join("projekt");
    std::fs::create_dir(&root)?;
    rebuild(bare, time, &meta, &root)?;
    compare(bare, time, &meta, &root, &work.join("vergleich.index"))?;
    Ok(super::stand::public(time, &meta))
}

/// Erkennt Rechte-, Ressourcen- und I/O-Fehler in Git-Ausgaben, die nicht auf
/// eine beschädigte Sicherung hindeuten.
pub(super) fn is_os_error(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "permission denied",
        "zugriff verweigert",
        "resource temporarily unavailable",
        "interrupted",
        "too many open files",
        "input/output error",
        "i/o error",
        "out of memory",
        "cannot allocate memory",
        "read-only file system",
        "device or resource busy",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Erkennt Git-Meldungen, die auf echte Integritäts- oder Formatfehler
/// hinweisen. Umgebungs-, Start-, Rechte- und I/O-Fehler geben immer `false`.
pub(super) fn is_integrity_git_error(text: &str) -> bool {
    if super::command::is_out_of_space(text)
        || super::command::out_of_space(text)
        || is_os_error(text)
    {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    if [
        "no such file or directory",
        "not found",
        "nicht gestartet",
        "konnte nicht gestartet",
        "could not start",
        "unable to create temporary",
        "unable to write",
        "file exists",
        "git ist fehlgeschlagen",
        "neuere version",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        return false;
    }
    [
        "corrupt",
        "bad object",
        "bad sha1",
        "bad tree",
        "bad commit",
        "bad tag",
        "bad ref",
        "bad pack",
        "invalid object",
        "invalid ref",
        "invalid tree",
        "invalid sha1",
        "missing ",
        "broken link",
        "mismatch",
        "inflate",
        "zlib",
        "packfile",
        "pack has bad object",
        "truncated",
        "early eof",
        "malformed",
        "not a valid object",
        "unable to read tree",
        "unable to read commit",
        "unable to read blob",
        "unable to read sha1",
        "failed to read object",
        "failed to parse",
        "did not send all necessary objects",
        "unpacked object",
        "loose object",
        "sha1 file",
        "index file",
        "checksum",
        "is empty",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Scheitert git an der Sicherung selbst, ist sie beschädigt. Ein volles
/// Laufwerk, ein abgezogenes oder ein vorübergehender Systemfehler sagt nichts
/// über sie.
fn judge(err: BackupError, dir: &Path) -> BackupError {
    let folder = dir.parent().unwrap_or(dir);
    match err {
        BackupError::FolderMissing(_) => err,
        _ if !folder.is_dir() => BackupError::FolderMissing(folder.display().to_string()),
        BackupError::Git(text) if is_integrity_git_error(&text) => BackupError::Damaged(text),
        err => err,
    }
}

fn is_bad_fsck_line(line: &str) -> bool {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("error in ") || lower.starts_with("warning in ") {
        // Eigenheiten alter Commits (z. B. fehlende E-Mail, kaputtes Datum)
        // zählen nicht, echte Struktur-/Objektschäden schon.
        return [
            "corrupt",
            "missing ",
            "broken link",
            "mismatch",
            "truncated",
            "checksum",
            "zlib",
            "inflate",
            "invalid sha1",
            "invalid object",
            "bad object",
            "is empty",
        ]
        .iter()
        .any(|word| lower.contains(word));
    }
    [
        "corrupt",
        "missing ",
        "mismatch",
        "broken link",
        "invalid",
        "bad object",
        "bad tree",
        "bad commit",
        "bad tag",
        "bad ref",
        "truncated",
        "checksum",
        "zlib",
        "inflate",
        "failed to parse",
        "packfile",
        "cannot be accessed",
        "is empty",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

/// Lässt git jedes Objekt nachrechnen. Eigenheiten alter Commits, die git nur
/// bemängelt, zählen nicht: Sie sind im Projekt genauso.
pub(super) fn check(bare: &Path) -> Result<(), BackupError> {
    /// Nur Formatfehler alter Objekte (Bit 0) sind unkritisch; fehlende Objekte,
    /// kaputte Packs oder kaputte Verweise (Bits 1..=6) sind echte Schäden.
    const BENIGN_OBJECT_LINT: i32 = 1;
    let out = run(
        git(bare, Some(bare), None).args(["fsck", "--full", "--no-dangling", "--no-progress"]),
        None,
    )?;
    let text = format!("{}\n{}", out.stderr, out.stdout);
    if out_of_space(&text) || is_os_error(&text) {
        return out.ok().map(|_| ());
    }
    let bad = text.lines().find(|line| is_bad_fsck_line(line));
    match (bad, out.code) {
        (Some(line), _) => Err(BackupError::Damaged(line.trim().to_string())),
        (None, Some(code)) if code < 128 && (code & !BENIGN_OBJECT_LINT) == 0 => Ok(()),
        (None, Some(code)) if code < 128 => out
            .ok()
            .map(|_| ())
            .map_err(|e| BackupError::Damaged(e.to_string())),
        _ => out.ok().map(|_| ()).map_err(|err| match err {
            BackupError::Git(msg) if is_integrity_git_error(&msg) => BackupError::Damaged(msg),
            other => other,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judge_laesst_umgebungs_und_io_fehler_unangetastet() {
        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("sicherung");
        std::fs::create_dir(&saved).unwrap();

        for msg in [
            "fatal: cannot open file: Permission denied",
            "fatal: unable to read: Input/output error",
            "fatal: Too many open files",
            "fatal: Resource temporarily unavailable",
            "fatal: out of memory",
            "Auf dem Laufwerk ist kein Platz mehr.",
            "git konnte nicht gestartet werden: Permission denied",
            "Sie stammt aus einer neueren Version von DEVwerft.",
        ] {
            let err = judge(BackupError::Git(msg.into()), &saved);
            assert!(
                !matches!(err, BackupError::Damaged(_)),
                "fälschlich als beschädigt eingestuft: {msg} -> {err:?}"
            );
        }
        assert!(matches!(
            judge(BackupError::Io("PermissionDenied".into()), &saved),
            BackupError::Io(_)
        ));
        assert!(matches!(
            judge(
                BackupError::Git("fatal: bad object deadbeef".into()),
                &saved
            ),
            BackupError::Damaged(_)
        ));
        assert!(matches!(
            judge(
                BackupError::Git("error: object file abc is corrupt".into()),
                &saved
            ),
            BackupError::Damaged(_)
        ));
    }

    #[test]
    fn fsck_filter_erkennt_echte_schaeden_und_duldet_alte_commit_eigenheiten() {
        assert!(!is_bad_fsck_line(
            "error in commit abc: missingEmail: invalid author"
        ));
        assert!(!is_bad_fsck_line(
            "warning in commit abc: badDate: invalid date"
        ));
        assert!(is_bad_fsck_line("error in commit abc: corrupt header"));
        assert!(is_bad_fsck_line("error in blob abc: is empty"));
        assert!(is_bad_fsck_line(
            "error: refs/heads/main: invalid sha1 pointer 0000"
        ));
        assert!(is_bad_fsck_line("missing blob 0123456789abcdef"));
        assert!(is_bad_fsck_line("broken link from commit a to tree b"));
        assert!(is_bad_fsck_line(
            "fatal: packfile objects/pack/x.pack cannot be accessed"
        ));
        // Fortschrittsmeldungen sind keine Fehler.
        assert!(!is_bad_fsck_line(
            "Checking object directories: 100% (256/256), done."
        ));
    }
}
