//! Der eine Weg, Programme zu starten (ADR-0061). Agenten und ihr Code gehen
//! zusätzlich über [`crate::sandbox::command`].

use std::ffi::OsStr;
use std::process::Command;

/// Wie [`Command::new`], aber unter Windows ohne Konsolenfenster. Die App hat
/// keine eigene Konsole, deshalb gäbe Windows sonst jedem Programm ein
/// sichtbares Fenster, und wer es schließt, beendet das Programm. So teilen
/// sich das Programm und alles, was es startet, eine unsichtbare Konsole.
pub fn command(program: impl AsRef<OsStr>) -> Command {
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
