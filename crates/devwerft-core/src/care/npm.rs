//! Ausweg um einen Fehler in npm 10 (ADR-0114): Steigt ein Paket mit
//! Peer-Abhängigkeiten, etwa vitest 3 auf 4, bricht npm mit „Cannot read
//! properties of null (reading 'edgesOut')“ ab. Es stolpert beim Suchen, die
//! Versionen selbst passen meist. npm 11 hat den Fehler nicht mehr, Node.js 22
//! bringt aber npm 10 mit.

use std::fs;
use std::path::Path;

use super::tool::DirRunner;
use crate::ecc::{CommandOutput, RunError};
use crate::storage::write_atomic;

const LOCKS: [&str; 2] = ["package-lock.json", "npm-shrinkwrap.json"];
/// Nur die Sperrdatei schreiben, nichts herunterladen oder ausführen.
const DRY: [&str; 2] = ["--package-lock-only", "--ignore-scripts"];

fn stumbled(out: &CommandOutput) -> bool {
    !out.success
        && [&out.stderr, &out.stdout]
            .iter()
            .any(|t| t.contains("edgesOut"))
}

/// Führt `npm` aus. Stolpert es über den eigenen Fehler, entsteht die
/// Sperrdatei erst ohne Blick auf Peer-Abhängigkeiten. Sie gilt nur, wenn npm
/// sie danach mit strengem Blick annimmt. Sonst ist sie wie vorher, und statt
/// des Absturzes steht da, welche Versionen nicht zusammenpassen.
pub(crate) fn npm<R: DirRunner>(
    runner: &R,
    dir: &Path,
    args: &[&str],
) -> Result<CommandOutput, RunError> {
    let first = runner.run_in(dir, "npm", args)?;
    if !matches!(args.first(), Some(&("install" | "update"))) || !stumbled(&first) {
        return Ok(first);
    }
    let before = LOCKS.map(|lock| (dir.join(lock), fs::read(dir.join(lock)).ok()));
    let result = detour(runner, dir, args, first);
    if !matches!(&result, Ok(out) if out.success) {
        for (path, old) in before {
            if fs::read(&path).ok() == old {
                continue;
            }
            match old {
                Some(bytes) => write_atomic(&path, &bytes),
                None => fs::remove_file(&path),
            }
            .map_err(|err| RunError::Io(err.to_string()))?;
        }
    }
    result
}

fn detour<R: DirRunner>(
    runner: &R,
    dir: &Path,
    args: &[&str],
    first: CommandOutput,
) -> Result<CommandOutput, RunError> {
    let resolve =
        |args: &[&str], peers: &str| runner.run_in(dir, "npm", &[args, &DRY, &[peers]].concat());
    if !resolve(args, "--legacy-peer-deps")?.success {
        return Ok(first);
    }
    // `npm update` suchte noch einmal neu und stolperte wieder. `install`
    // nimmt, was in der Sperrdatei steht, und prüft es.
    let install: Vec<&str> = std::iter::once("install")
        .chain(args.iter().copied().filter(|a| a.starts_with('-')))
        .collect();
    let strict = resolve(&install, "--strict-peer-deps")?;
    if !strict.success {
        return Ok(strict);
    }
    runner.run_in(dir, "npm", &install)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const CRASH: &str = "npm error Cannot read properties of null (reading 'edgesOut')";

    /// npm 10: stürzt ab, solange die Sperrdatei nicht schon passt.
    #[derive(Default)]
    struct Old {
        calls: RefCell<Vec<String>>,
        conflict: bool,
        offline: bool,
    }

    impl DirRunner for Old {
        fn run_in(
            &self,
            dir: &Path,
            program: &str,
            args: &[&str],
        ) -> Result<CommandOutput, RunError> {
            assert_eq!(program, "npm");
            self.calls.borrow_mut().push(args.join(" "));
            let lock = dir.join("package-lock.json");
            let fits = || fs::read_to_string(&lock).is_ok_and(|t| t == "neu");
            let error = if args.contains(&"--legacy-peer-deps") {
                fs::write(&lock, "neu").unwrap();
                self.offline.then_some("ENOTFOUND")
            } else if args.contains(&"--strict-peer-deps") && self.conflict {
                Some("ERESOLVE vite@5 passt nicht")
            } else {
                (args[0] == "update" || !fits()).then_some(CRASH)
            };
            Ok(CommandOutput {
                success: error.is_none(),
                stdout: String::new(),
                stderr: error.unwrap_or_default().into(),
            })
        }
    }

    fn project(lock: Option<&str>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        if let Some(lock) = lock {
            fs::write(dir.path().join("package-lock.json"), lock).unwrap();
        }
        dir
    }

    #[test]
    fn umgeht_den_absturz_und_prueft_streng_nach() {
        let dir = project(Some("alt"));
        let old = Old::default();
        assert!(npm(&old, dir.path(), &["install"]).unwrap().success);
        assert_eq!(
            *old.calls.borrow(),
            [
                "install",
                "install --package-lock-only --ignore-scripts --legacy-peer-deps",
                "install --package-lock-only --ignore-scripts --strict-peer-deps",
                "install"
            ]
        );
        // Ist der Weg frei, genügt ein Aufruf.
        old.calls.borrow_mut().clear();
        assert!(npm(&old, dir.path(), &["install"]).unwrap().success);
        assert_eq!(old.calls.borrow().len(), 1);
    }

    #[test]
    fn nach_update_prueft_install_ohne_neu_zu_suchen() {
        let dir = project(Some("alt"));
        let old = Old::default();
        let out = npm(&old, dir.path(), &["update", "vite", "--before=x"]).unwrap();
        assert!(out.success);
        assert_eq!(
            old.calls.borrow()[2..],
            [
                "install --before=x --package-lock-only --ignore-scripts --strict-peer-deps",
                "install --before=x"
            ]
        );
    }

    #[test]
    fn echter_konflikt_wird_genannt_und_aendert_nichts() {
        for lock in [Some("alt"), None] {
            let dir = project(lock);
            let old = Old {
                conflict: true,
                ..Old::default()
            };
            let out = npm(&old, dir.path(), &["install"]).unwrap();
            assert!(!out.success);
            assert!(out.stderr.contains("vite@5 passt nicht"));
            assert_eq!(
                fs::read_to_string(dir.path().join("package-lock.json"))
                    .ok()
                    .as_deref(),
                lock
            );
        }
    }

    #[test]
    fn hilft_der_ausweg_nicht_bleibt_der_erste_fehler() {
        let dir = project(Some("alt"));
        let old = Old {
            offline: true,
            ..Old::default()
        };
        let out = npm(&old, dir.path(), &["install"]).unwrap();
        assert!(!out.success && out.stderr.contains("edgesOut"));
        let lock = fs::read_to_string(dir.path().join("package-lock.json")).unwrap();
        assert_eq!(lock, "alt");
    }
}
