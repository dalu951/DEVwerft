//! Der eine Weg, Programme zu starten (ADR-0061). Agenten und ihr Code gehen
//! zusätzlich über [`crate::sandbox::command`].

use std::ffi::OsStr;
use std::process::Command;

/// Wie [`Command::new`], aber unter Windows ohne Konsolenfenster. Die App hat
/// keine eigene Konsole, deshalb gäbe Windows sonst jedem Programm ein
/// sichtbares Fenster, und wer es schließt, beendet das Programm. So teilen
/// sich das Programm und alles, was es startet, eine unsichtbare Konsole.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(all(windows, debug_assertions))]
    shorten_path();
    #[cfg_attr(not(windows), expect(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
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
