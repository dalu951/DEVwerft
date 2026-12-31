//! Der eine Weg, Programme zu starten (ADR-0061). Agenten und ihr Code gehen
//! zusätzlich über [`crate::sandbox::command`].

use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};

/// Wie [`Command::new`], aber unter Windows ohne Konsolenfenster. Die App hat
/// keine eigene Konsole, deshalb gäbe Windows sonst jedem Programm ein
/// sichtbares Fenster, und wer es schließt, beendet das Programm. So teilen
/// sich das Programm und alles, was es startet, eine unsichtbare Konsole.
/// Aus einem AppImage heraus bekommt es die Umgebung des Nutzers.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(all(windows, debug_assertions))]
    shorten_path();
    let mut command = Command::new(program);
    leave_package(&mut command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Wartet auf ein Programm, das so lange als in Benutzung gilt.
pub trait HeldOutput {
    /// Wie [`Command::output`], aber DEVwerft tauscht das Programm nicht aus,
    /// während es läuft (ADR-0118).
    fn held_output(&mut self) -> std::io::Result<Output>;
}

impl HeldOutput for Command {
    fn held_output(&mut self) -> std::io::Result<Output> {
        let _busy = in_use();
        self.output()
    }
}

struct Gate {
    using: usize,
    closed: bool,
}

static GATE: Mutex<Gate> = Mutex::new(Gate {
    using: 0,
    closed: false,
});
static OPENED: Condvar = Condvar::new();

thread_local! {
    /// Dieser Thread tauscht gerade aus und probiert dabei selbst Programme.
    static ALONE: Cell<bool> = const { Cell::new(false) };
}

fn gate() -> MutexGuard<'static, Gate> {
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Solange es diesen Wert gibt, tauscht DEVwerft seine Werkzeuge nicht aus.
#[must_use]
pub struct InUse(());

/// Meldet ein Programm an, bevor es startet (ADR-0118). Wartet, solange gerade
/// ausgetauscht wird, das sind höchstens Sekunden.
pub fn in_use() -> InUse {
    let mut gate = gate();
    while gate.closed && !ALONE.get() {
        gate = OPENED.wait(gate).unwrap_or_else(|e| e.into_inner());
    }
    gate.using += 1;
    InUse(())
}

impl Drop for InUse {
    fn drop(&mut self) {
        gate().using -= 1;
    }
}

/// Solange es diesen Wert gibt, startet nur dieser Thread Programme.
#[must_use]
pub struct Alone {
    /// An den Thread gebunden, der ihn bekam.
    _here: std::marker::PhantomData<*const ()>,
}

/// `None`, wenn noch etwas läuft oder schon jemand austauscht.
pub fn alone() -> Option<Alone> {
    let mut gate = gate();
    if gate.using > 0 || gate.closed {
        return None;
    }
    gate.closed = true;
    ALONE.set(true);
    Some(Alone {
        _here: std::marker::PhantomData,
    })
}

impl Drop for Alone {
    fn drop(&mut self) {
        ALONE.set(false);
        gate().closed = false;
        OPENED.notify_all();
    }
}

/// Für Programme, die schon fertig aufgebaut sind, sonst [`command`].
pub fn leave_package(command: &mut Command) {
    for (name, value) in without_package() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// Was ein fremdes Programm in seiner Umgebung anders braucht als diese App:
/// `None` heißt entfernen. Ein AppImage bringt eigene Bibliotheken mit und nennt
/// sie in `LD_LIBRARY_PATH`, `PYTHONHOME` und mehr. Erbt das ein Programm des
/// Nutzers, lädt es die falschen: Python startet dann gar nicht, auf neueren
/// Systemen auch `/usr/bin/env` nicht, und damit kein Agent aus npm (ADR-0105).
pub fn without_package() -> &'static [(OsString, Option<OsString>)] {
    static CHANGES: OnceLock<Vec<(OsString, Option<OsString>)>> = OnceLock::new();
    CHANGES.get_or_init(|| match std::env::var_os("APPDIR") {
        Some(package) if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() => {
            outside(Path::new(&package), std::env::vars_os())
        }
        _ => Vec::new(),
    })
}

fn outside(
    package: &Path,
    vars: impl Iterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, Option<OsString>)> {
    let own = |name: &OsStr| {
        ["APPDIR", "APPIMAGE", "ARGV0", "OWD"]
            .iter()
            .any(|n| name == *n)
    };
    vars.filter_map(|(name, value)| {
        if own(&name) {
            return Some((name, None));
        }
        let paths: Vec<_> = std::env::split_paths(&value).collect();
        if !paths.iter().any(|path| path.starts_with(package)) {
            return None;
        }
        // Leere Einträge hinterlässt das AppImage selbst. Sie hießen „der Projektordner“.
        let rest = paths
            .iter()
            .filter(|path| !path.starts_with(package) && !path.as_os_str().is_empty());
        let rest = std::env::join_paths(rest).ok().filter(|r| !r.is_empty());
        Some((name, rest))
    })
    .collect()
}

/// Bei `cargo test` und `tauri dev` hängt Cargo unter Windows jeden Bauordner von
/// whisper.cpp an `PATH`. Mit mehr als 8191 Zeichen findet `cmd.exe` dann gar
/// kein Programm mehr. Fertige Fassungen startet Cargo nicht.
#[cfg(all(windows, debug_assertions))]
fn shorten_path() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if let Some(path) = std::env::var_os("PATH").and_then(|p| without_build_dirs(&p)) {
            // SAFETY: Unter Windows darf man das auch mit mehreren Threads.
            unsafe { std::env::set_var("PATH", path) };
        }
    });
}

#[cfg(any(test, all(windows, debug_assertions)))]
fn without_build_dirs(path: &OsStr) -> Option<std::ffi::OsString> {
    let keep = |dir: &std::path::PathBuf| {
        !dir.iter()
            .any(|part| part.to_string_lossy().starts_with("whisper-rs-sys"))
    };
    std::env::join_paths(std::env::split_paths(path).filter(keep)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[cfg(unix)]
    #[test]
    fn programme_des_nutzers_sehen_nichts_vom_appimage() {
        let vars = [
            (
                "LD_LIBRARY_PATH",
                "/tmp/.mount_a/usr/lib/:/tmp/.mount_a/lib/:",
            ),
            ("PATH", "/tmp/.mount_a/usr/bin/:/home/mia/bin:/usr/bin"),
            ("PYTHONHOME", "/tmp/.mount_a/usr/"),
            ("APPIMAGE", "/home/mia/Devwerft.AppImage"),
            ("HOME", "/home/mia"),
            ("LISTE", "eins::zwei"),
        ];
        let vars = vars.map(|(name, value)| (OsString::from(name), OsString::from(value)));
        let changes = outside(Path::new("/tmp/.mount_a"), vars.into_iter());
        let expected = [
            ("LD_LIBRARY_PATH", None),
            ("PATH", Some("/home/mia/bin:/usr/bin")),
            ("PYTHONHOME", None),
            ("APPIMAGE", None),
        ];
        let expected = expected.map(|(name, value)| (name.into(), value.map(OsString::from)));
        assert_eq!(changes, expected);
    }

    #[test]
    fn bauordner_verschwinden_aus_dem_suchpfad() {
        let dirs = |names: &[&str]| std::env::join_paths(names.iter().map(PathBuf::from)).unwrap();
        let long = dirs(&[
            "target/debug/build/whisper-rs-sys/1a/out/build",
            "target/debug/build/whisper-rs-sys-1a/out/build/src",
            "bin",
            "nodejs",
        ]);
        assert_eq!(without_build_dirs(&long), Some(dirs(&["bin", "nodejs"])));
    }
}
