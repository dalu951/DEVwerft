//! Liegt der Sicherungsordner auf demselben Laufwerk wie die Daten? Dann hilft
//! er nicht gegen einen Defekt.

use std::path::Path;

/// `false`, wenn es sich nicht feststellen lässt.
pub fn same_drive(a: &Path, b: &Path) -> bool {
    drive(a).is_some_and(|a| drive(b) == Some(a))
}

#[cfg(unix)]
fn drive(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| m.dev())
}

/// Laufwerksbuchstabe oder Netzfreigabe.
#[cfg(not(unix))]
fn drive(path: &Path) -> Option<String> {
    let path = dunce::canonicalize(path).ok()?;
    let first = path.components().next()?;
    Some(first.as_os_str().to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nachbarordner_liegen_auf_demselben_laufwerk() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sicherung");
        std::fs::create_dir(&sub).unwrap();
        assert!(same_drive(dir.path(), &sub));
        assert!(!same_drive(dir.path(), &dir.path().join("fehlt")));
    }
}
