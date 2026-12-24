//! Windows: Agenten laufen unter einem eigenen Konto (ADR-0090). Es darf nur,
//! was die Regeln erlauben, und zwar doppelt geprüft:
//!
//! 1. Das Konto gehört zu einer eigenen Gruppe. Nur erlaubte Ordner lassen sie
//!    herein, den Benutzerordner kann es sonst nicht lesen.
//! 2. Jeder erlaubte Ordner hat zusätzlich eine eigene Kennung. Ein Lauf bekommt
//!    nur die Kennungen seiner Ordner, damit der Agent eines Projekts nicht an
//!    ein anderes kommt, für das die Gruppe schon einmal freigegeben war.
//!
//! Die Konten legt eine einmalige Einrichtung mit Administratorrechten an.

mod access;
mod account;
mod objects;
mod relay;
mod setup;
mod shell;
mod sid;

pub(super) use access::apply;
pub(super) use account::{firewall_blocks, ready};
pub(super) use relay::{relay, works};
pub use setup::{remove, setup};
pub(super) use shell::find as find_shell;

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;

/// Text für Windows, mit abschließender Null.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Fehler einer Funktion, die ihren Fehlercode zurückgibt.
fn check(code: u32) -> io::Result<()> {
    match code {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

/// Fehler einer Funktion, die nur Erfolg oder Misserfolg meldet.
fn check_bool(done: i32) -> io::Result<()> {
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Einstieg für die Rollen, die das eigene Programm beim Abschotten spielt.
/// Kehrt nur zurück, wenn der Aufruf keine davon meint.
pub fn play_role() {
    let mut args = std::env::args_os().skip(1);
    let Some(role) = args.next() else { return };
    let code = match role.to_str() {
        Some(relay::OUTER) => relay::outer(args.collect()),
        Some(relay::MIDDLE) => relay::middle(),
        Some(relay::INNER) => relay::inner(),
        Some(setup::INSTALL) => setup::install_elevated(args.next()),
        Some(setup::UNINSTALL) => setup::uninstall_elevated(args.next()),
        _ => return,
    };
    std::process::exit(code);
}
