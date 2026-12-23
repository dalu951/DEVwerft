//! Abstürze, die Rust nicht mitbekommt, etwa Speicherfehler in WebKit oder
//! libgit2. Im Absturz ist fast nichts mehr erlaubt, deshalb landet nur ein
//! einziges Byte in einer schon offenen Datei. Den Bericht daraus macht der
//! nächste Start. Ein Speicherabbild entsteht bewusst nicht.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static MARK: OnceLock<File> = OnceLock::new();
static IGNORE: AtomicBool = AtomicBool::new(false);

/// Ab jetzt schreibt der Panic-Hook den genaueren Bericht. Das Abbruchsignal,
/// das auf eine Panic folgt, soll ihn nicht ersetzen.
pub fn ignore() {
    IGNORE.store(true, Ordering::Relaxed);
}

fn mark(code: u8) {
    if !IGNORE.load(Ordering::Relaxed)
        && let Some(mut file) = MARK.get()
    {
        let _ = file.write(&[code]);
    }
}

pub fn install(path: &Path) {
    let file = OpenOptions::new().create(true).append(true).open(path);
    if let Ok(file) = file
        && MARK.set(file).is_ok()
    {
        system::install();
    }
}

pub use system::describe;

#[cfg(unix)]
mod system {
    use std::ptr;
    use std::sync::OnceLock;

    const SIGNALS: [(i32, &str); 6] = [
        (libc::SIGSEGV, "SIGSEGV, Speicherzugriffsfehler"),
        (libc::SIGBUS, "SIGBUS, Speicherzugriffsfehler"),
        (libc::SIGILL, "SIGILL, ungültiger Befehl"),
        (libc::SIGFPE, "SIGFPE, Rechenfehler"),
        (libc::SIGTRAP, "SIGTRAP, Abbruch durch eine Bibliothek"),
        (libc::SIGABRT, "SIGABRT, Abbruch durch eine Bibliothek"),
    ];

    /// Was vorher galt. Rust erkennt so weiterhin einen übergelaufenen Stapel.
    static BEFORE: OnceLock<[libc::sigaction; SIGNALS.len()]> = OnceLock::new();

    pub fn describe(code: u8) -> String {
        SIGNALS
            .iter()
            .find(|(signal, _)| *signal == i32::from(code))
            .map_or_else(|| format!("Signal {code}"), |(_, text)| (*text).to_string())
    }

    pub fn install() {
        // SAFETY: `sigaction` ist eine C-Struktur, für die lauter Nullen gültig sind.
        let mut before: [libc::sigaction; SIGNALS.len()] = unsafe { std::mem::zeroed() };
        for ((signal, _), old) in SIGNALS.iter().zip(&mut before) {
            // SAFETY: Liest nur die bestehende Behandlung in eigenen Speicher.
            unsafe { libc::sigaction(*signal, ptr::null(), old) };
        }
        if BEFORE.set(before).is_err() {
            return;
        }
        let handler: extern "C" fn(i32, *mut libc::siginfo_t, *mut libc::c_void) = on_signal;
        for (signal, _) in SIGNALS {
            // SAFETY: `on_signal` ruft nur auf, was in einem Signal erlaubt ist.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = handler as usize;
                action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(signal, &action, ptr::null_mut());
            }
        }
    }

    extern "C" fn on_signal(signal: i32, info: *mut libc::siginfo_t, _context: *mut libc::c_void) {
        super::mark(signal as u8);
        // Ein echter Fehler wiederholt sich nach der Rückkehr und trifft dann auf
        // die vorherige Behandlung. Ein geschicktes Signal käme nicht wieder.
        // SAFETY: Das System übergibt eine gültige `siginfo_t`; `sigaction`,
        // `signal` und `raise` sind in einem Signal erlaubt.
        unsafe {
            let real = !info.is_null() && (*info).si_code > 0 && signal != libc::SIGTRAP;
            let before = BEFORE
                .get()
                .zip(SIGNALS.iter().position(|(s, _)| *s == signal))
                .map(|(all, at)| &all[at]);
            match before {
                Some(before) if real => {
                    libc::sigaction(signal, before, ptr::null_mut());
                }
                _ => {
                    libc::signal(signal, libc::SIG_DFL);
                    libc::raise(signal);
                }
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    };

    pub fn describe(_code: u8) -> String {
        "Unbehandelte Ausnahme in Windows".to_string()
    }

    pub fn install() {
        // SAFETY: Die Funktion bleibt für die ganze Laufzeit gültig.
        unsafe { SetUnhandledExceptionFilter(Some(on_exception)) };
    }

    unsafe extern "system" fn on_exception(_info: *const EXCEPTION_POINTERS) -> i32 {
        super::mark(1);
        // EXCEPTION_CONTINUE_SEARCH: Windows beendet die App wie sonst auch.
        0
    }
}
