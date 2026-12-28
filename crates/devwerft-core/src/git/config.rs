//! Ändert `.git/config`, ohne die Datei auszutauschen. Git und libgit2 legen eine
//! neue an ihre Stelle. In der Abschottung eines laufenden Agenten verschwände
//! damit der Schreibschutz, der auf der alten liegt (ADR-0043), und ein Agent,
//! der gerade startet, fände sie nicht.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use git2::{Config, ErrorClass, Repository};

use super::GitError;
use super::locks::abandoned;

/// So lange wartet eine Änderung auf eine andere.
const PATIENCE: Duration = Duration::from_secs(10);

/// Je App ändert nur einer zugleich. So räumt auch nur einer eine Sperre weg, die
/// ein Absturz hinterließ, und nie die frische eines anderen.
static ALONE: Mutex<()> = Mutex::new(());

/// Die Sperre von Git selbst: Solange es die Datei gibt, ändert niemand sonst
/// etwas.
struct Lock(PathBuf);

impl Lock {
    fn take(path: PathBuf) -> std::io::Result<Self> {
        let since = Instant::now();
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Self(path)),
                Err(err) if err.kind() == ErrorKind::AlreadyExists && abandoned(&path) => {
                    fs::remove_file(&path)?;
                }
                Err(err)
                    if err.kind() == ErrorKind::AlreadyExists && since.elapsed() < PATIENCE =>
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(err) => return Err(err),
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Schreibt über den alten Inhalt. Die Datei wird nie kürzer, denn libgit2 fragt
/// erst nach der Länge und liest dann genau so viel, sonst meldet es einen Fehler.
/// Den Rest füllen leere Zeilen.
fn overwrite(path: &std::path::Path, text: &[u8]) -> std::io::Result<()> {
    let mut file: File = OpenOptions::new().write(true).open(path)?;
    let before = file.metadata()?.len() as usize;
    let mut padded = text.to_vec();
    padded.resize(before.max(text.len()), b'\n');
    file.write_all(&padded)
}

/// Der Inhalt ohne die leeren Zeilen, mit denen [`overwrite`] auffüllt.
fn trimmed(text: &[u8]) -> &[u8] {
    let end = text.iter().rposition(|b| *b != b'\n').map_or(0, |i| i + 1);
    &text[..text.len().min(end + 1)]
}

/// Liest, was die Einstellungen braucht. Wer genau beim Schreiben hineinsieht,
/// findet Altes und Neues gemischt vor. Einen Augenblick später stimmt es.
pub(super) fn patiently<T>(read: impl Fn() -> Result<T, git2::Error>) -> Result<T, git2::Error> {
    for _ in 0..10 {
        match read() {
            Err(err) if err.class() == ErrorClass::Config => {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
    read()
}

/// Ändert die Einstellungen des Projekts, auch die für seine Arbeitskopien.
pub(super) fn edit(
    repo: &Repository,
    work: impl FnOnce(&mut Config) -> Result<(), git2::Error>,
) -> Result<(), GitError> {
    let trouble = |err: std::io::Error| {
        GitError::Git(format!(
            "Die Git-Einstellungen des Projekts ließen sich nicht ändern: {err}"
        ))
    };
    let path = repo.commondir().join("config");
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let lock = Lock::take(path.with_file_name("config.lock")).map_err(trouble)?;
    // Geändert wird die Sperrdatei, übernommen nur ihr Inhalt.
    let before = fs::read(&path).map_err(trouble)?;
    let before = trimmed(&before);
    fs::write(&lock.0, before).map_err(trouble)?;
    work(&mut Config::open(&lock.0)?)?;
    let after = fs::read(&lock.0).map_err(trouble)?;
    if after != before {
        overwrite(&path, &after).map_err(trouble)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    fn project() -> (tempfile::TempDir, Repository) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        (dir, repo)
    }

    #[test]
    fn die_datei_bleibt_dieselbe() {
        let (_dir, repo) = project();
        let path = repo.commondir().join("config");
        // Ein zweiter Name zeigt, ob es noch dieselbe Datei ist.
        let twin = path.with_file_name("zwilling");
        fs::hard_link(&path, &twin).unwrap();
        edit(&repo, |c| c.set_str("branch.a.description", "Zwei\nZeilen")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), fs::read(&twin).unwrap());
        let value = |key: &str| repo.config().unwrap().snapshot().unwrap().get_string(key);
        assert_eq!(value("branch.a.description").unwrap(), "Zwei\nZeilen");

        edit(&repo, |c| c.remove("branch.a.description")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), fs::read(&twin).unwrap());
        assert!(value("branch.a.description").is_err());
        assert!(!path.with_file_name("config.lock").exists());
    }

    #[test]
    fn ein_fehler_aendert_nichts_und_gibt_die_sperre_frei() {
        let (_dir, repo) = project();
        let path = repo.commondir().join("config");
        let before = fs::read(&path).unwrap();
        let result = edit(&repo, |c| {
            c.set_str("branch.a.x", "1")?;
            Err(git2::Error::from_str("nein"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        edit(&repo, |c| c.set_str("branch.a.x", "1")).unwrap();
    }

    #[test]
    fn eine_sperre_aus_einem_absturz_haelt_nicht_auf() {
        let (_dir, repo) = project();
        let lock = repo.commondir().join("config.lock");
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        File::create(&lock).unwrap().set_modified(old).unwrap();
        let since = Instant::now();
        edit(&repo, |c| c.set_str("branch.a.x", "1")).unwrap();
        assert!(since.elapsed() < PATIENCE);
        assert!(!lock.exists());
    }

    #[test]
    fn gleichzeitige_aenderungen_gehen_nicht_verloren() {
        let (dir, repo) = project();
        std::thread::scope(|scope| {
            for i in 0..8 {
                let path = dir.path();
                scope.spawn(move || {
                    let repo = Repository::open(path).unwrap();
                    edit(&repo, |c| c.set_str(&format!("branch.b{i}.x"), "1")).unwrap();
                });
            }
        });
        let config = repo.config().unwrap().snapshot().unwrap();
        for i in 0..8 {
            assert_eq!(config.get_string(&format!("branch.b{i}.x")).unwrap(), "1");
        }
    }

    /// Ändert laufend etwas und sammelt die Fehler von vier Lesern.
    fn failures(read: impl Fn(&Path) -> Result<(), git2::Error> + Sync) -> Vec<String> {
        let (dir, repo) = project();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let readers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        let mut failed = Vec::new();
                        while !done.load(Ordering::Relaxed) {
                            failed.extend(read(dir.path()).err().map(|e| e.message().to_string()));
                        }
                        failed
                    })
                })
                .collect();
            for _ in 0..200 {
                let text = "lang ".repeat(400);
                edit(&repo, |c| c.set_str("branch.a.description", &text)).unwrap();
                edit(&repo, |c| c.remove("branch.a.description")).unwrap();
            }
            done.store(true, Ordering::Relaxed);
            readers
                .into_iter()
                .flat_map(|reader| reader.join().unwrap())
                .collect()
        })
    }

    /// libgit2 fragt erst nach der Länge und liest dann genau so viel.
    #[test]
    fn die_datei_wird_beim_lesen_nie_kuerzer() {
        let failed = failures(|dir| Repository::open(dir)?.config()?.snapshot().map(drop));
        let short: Vec<_> = failed
            .iter()
            .filter(|e| e.contains("could not read"))
            .collect();
        assert!(short.is_empty(), "{short:?}");
    }

    #[test]
    fn wer_gleichzeitig_liest_bekommt_nie_einen_fehler() {
        let failed =
            failures(|dir| patiently(|| Repository::open(dir)?.config()?.snapshot()).map(drop));
        assert!(failed.is_empty(), "{failed:?}");
    }

    #[test]
    fn halb_geschriebenes_liest_es_noch_einmal_und_echte_fehler_bleiben() {
        let (dir, repo) = project();
        let path = repo.commondir().join("config");
        let whole = fs::read(&path).unwrap();
        fs::write(&path, "[core]\nlang lang\n").unwrap();
        let open = || patiently(|| Repository::open(dir.path()));
        assert!(open().is_err());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(30));
                fs::write(&path, &whole).unwrap();
            });
            assert!(open().is_ok());
        });
    }

    #[test]
    fn viele_aenderungen_lassen_die_datei_nicht_wachsen() {
        let (_dir, repo) = project();
        let path = repo.commondir().join("config");
        let round = || {
            edit(&repo, |c| c.set_str("branch.a.description", "Ein Satz")).unwrap();
            edit(&repo, |c| c.remove("branch.a.description")).unwrap();
            fs::metadata(&path).unwrap().len()
        };
        let first = round();
        for _ in 0..8 {
            assert_eq!(round(), first);
        }
    }
}
