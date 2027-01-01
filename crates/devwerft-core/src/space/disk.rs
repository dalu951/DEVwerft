//! Messen und Löschen, ohne je einem Verweis zu folgen: Dahinter liegen fremde
//! Ordner. Was ein Agent angelegt hat, kann überallhin zeigen.

use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use crate::storage::with_path_lock;

/// So beginnen Ordner mit Entbehrlichem, das gerade gelöscht wird.
const ASIDE: &str = ".entbehrlich-";

pub(crate) fn is_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

/// Prüft schrittweise, dass `target` echt unter `base` liegt und weder
/// `target` noch eine Zwischenkomponente ein symbolischer Verweis ist.
pub(crate) fn is_real_dir_under(base: &Path, target: &Path) -> bool {
    let Ok(rel) = target.strip_prefix(base) else {
        return false;
    };
    if rel.as_os_str().is_empty() {
        return false;
    }
    let mut current = base.to_path_buf();
    for component in rel.components() {
        match component {
            std::path::Component::Normal(part) => {
                current.push(part);
                if !current.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

pub(crate) fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

/// Belegter Platz unter `path` ohne die Ordner in `without`. Was in `seen`
/// steht, zählt nicht noch einmal.
pub(crate) fn size(path: &Path, without: &[PathBuf], seen: &mut HashSet<(u64, u64)>) -> u64 {
    let mut sum = 0;
    let mut open = vec![path.to_path_buf()];
    while let Some(path) = open.pop() {
        if without.contains(&path) {
            continue;
        }
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if !first_time(&meta, seen) {
            continue;
        }
        sum += occupied(&meta);
        if meta.is_dir() {
            open.extend(children(&path));
        }
    }
    sum
}

/// Dateien mit mehreren Namen (pnpm) belegen den Platz nur einmal.
#[cfg(unix)]
fn first_time(meta: &Metadata, seen: &mut HashSet<(u64, u64)>) -> bool {
    use std::os::unix::fs::MetadataExt;
    seen.insert((meta.dev(), meta.ino()))
}

#[cfg(unix)]
fn occupied(meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn first_time(_meta: &Metadata, _seen: &mut HashSet<(u64, u64)>) -> bool {
    true
}

#[cfg(not(unix))]
fn occupied(meta: &Metadata) -> u64 {
    if meta.is_dir() { 0 } else { meta.len() }
}

/// Löscht Ordner. Erst wandern alle nach `beside`, das auf demselben Laufwerk
/// liegen muss, dann verschwinden sie. So findet niemand einen halben Ordner
/// vor. Verweise und Fehlendes bleiben unbeachtet.
pub(crate) fn discard(dirs: &[PathBuf], beside: &Path) -> io::Result<()> {
    let dirs: Vec<&PathBuf> = dirs
        .iter()
        .filter(|dir| is_real_dir_under(beside, dir))
        .collect();
    if dirs.is_empty() {
        return Ok(());
    }
    with_path_lock(beside, || {
        let dirs: Vec<&PathBuf> = dirs
            .into_iter()
            .filter(|dir| is_real_dir_under(beside, dir))
            .collect();
        if dirs.is_empty() {
            return Ok(());
        }
        let aside = tempfile::Builder::new().prefix(ASIDE).tempdir_in(beside)?;
        let moved = dirs
            .iter()
            .enumerate()
            .try_for_each(|(i, dir)| fs::rename(dir, aside.path().join(i.to_string())));
        let removed = remove(&aside.keep());
        moved.and(removed)
    })
}

/// Löscht, was ein Absturz mitten in [`discard`] liegen ließ.
pub(crate) fn sweep(beside: &Path) {
    // Sonst nähme das einem laufenden `discard` den Ordner weg.
    with_path_lock(beside, || {
        for path in children(beside) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(ASIDE)
                && is_dir(&path)
                && let Err(err) = remove(&path)
            {
                crate::diagnostics::fault("Rest nach dem Aufräumen nicht gelöscht", err);
            }
        }
    });
}

/// Go legt seine Pakete schreibgeschützt ab. Dann werden die Ordner erst
/// beschreibbar gemacht.
fn remove(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            unlock(dir);
            fs::remove_dir_all(dir)
        }
        done => done,
    }
}

#[cfg(unix)]
fn unlock(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        if is_dir(&dir) {
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
            open.extend(children(&dir));
        }
    }
}

/// Unter Windows hebt schon die Standardbibliothek den Schreibschutz auf.
#[cfg(not(unix))]
fn unlock(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loescht_ordner_ganz_und_raeumt_reste_weg() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("pakete");
        fs::create_dir_all(old.join("a/b")).unwrap();
        fs::write(old.join("a/b/c"), "x").unwrap();
        fs::create_dir_all(dir.path().join(".entbehrlich-alt/x")).unwrap();
        fs::write(dir.path().join("bleibt"), "x").unwrap();
        discard(&[old, dir.path().join("fehlt")], dir.path()).unwrap();
        sweep(dir.path());
        assert_eq!(children(dir.path()), [dir.path().join("bleibt")]);
    }

    #[cfg(unix)]
    #[test]
    fn schreibgeschuetztes_geht_auch_und_verweise_bleiben_heil() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let strange = dir.path().join("fremd");
        fs::create_dir(&strange).unwrap();
        fs::write(strange.join("brief"), vec![b'x'; 200_000]).unwrap();
        let cache = dir.path().join("cache/paket");
        fs::create_dir_all(&cache).unwrap();
        symlink(&strange, cache.join("hinaus")).unwrap();
        fs::set_permissions(&cache, fs::Permissions::from_mode(0o500)).unwrap();
        let outer = dir.path().join("cache");
        assert!(size(&outer, &[], &mut HashSet::new()) < 100_000);
        let link = dir.path().join("verweis");
        symlink(&strange, &link).unwrap();

        discard(&[outer.clone(), link.clone()], dir.path()).unwrap();
        assert!(!outer.exists() && link.exists());
        assert!(strange.join("brief").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn verweis_als_zwischenordner_schuetzt_fremde_ordner() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("data");
        fs::create_dir(&base).unwrap();
        let strange = dir.path().join("fremd");
        fs::create_dir_all(strange.join("cargo/registry")).unwrap();
        fs::write(strange.join("cargo/registry/brief"), "bleibt").unwrap();

        let link = base.join("agenten-cache");
        symlink(&strange, &link).unwrap();
        let via_link = link.join("cargo/registry");
        assert!(!is_real_dir_under(&base, &via_link));
        assert!(!is_real_dir_under(&base, &base));
        assert!(!is_real_dir_under(
            &base,
            &base.join("agenten-cache/../fremd")
        ));

        discard(&[via_link], &base).unwrap();
        assert!(strange.join("cargo/registry/brief").is_file());
        assert!(link.symlink_metadata().unwrap().is_symlink());
    }
}
