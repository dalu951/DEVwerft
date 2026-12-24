//! Git Bash im Schutz. Ihre Programme sprechen sich über einen gemeinsamen
//! Ordner im Speicher von Windows ab, den nur der angemeldete Nutzer anlegen
//! darf, nicht das Konto des Agenten. Ohne ihn startet weder `bash` noch ein
//! Git-Hook.
//!
//! Der Name des Ordners hängt davon ab, unter welchem Pfad Git Bash gestartet
//! wird. Jeder Lauf bekommt deshalb seinen eigenen Pfad (einen Verweis auf den
//! Ordner von Git) und dazu seinen eigenen Ordner. So teilt sich ein Agent weder
//! mit dem Nutzer noch mit einem anderen Agenten etwas.

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HANDLE, RtlNtStatusToDosError, UNICODE_STRING};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

use super::account::Names;
use super::relay::Descriptor;
use super::sid::Sid;
use super::{check_bool, wide};

const LIBRARY: &str = r"usr\bin\msys-2.0.dll";
/// So lange bleibt ein Verweis höchstens liegen, wenn die App abgestürzt ist.
const STALE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Git Bash unter dem eigenen Pfad eines Laufs.
pub(in crate::sandbox) struct Shell {
    /// Wo Git wirklich liegt.
    pub root: PathBuf,
    pub alias: PathBuf,
}

/// Der Ordner von Git, zu dem einer der Suchpfade gehört.
pub(in crate::sandbox) fn find<'a>(dirs: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    dirs.flat_map(|dir| dir.ancestors().take(4))
        .find(|dir| dir.join(LIBRARY).is_file())
        .map(Path::to_path_buf)
}

impl Shell {
    /// Legt in `folder` einen Verweis auf `root` für einen Lauf an.
    pub fn new(root: PathBuf, folder: &Path) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        std::fs::create_dir_all(folder)?;
        sweep(folder);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let name = format!(
            "{:x}-{:x}-{}",
            now.as_nanos(),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let alias = folder.join(name);
        junction::create(&root, &alias)?;
        Ok(Self { root, alias })
    }

    /// Ein Pfad im Ordner von Git unter seinem Namen in diesem Lauf.
    pub fn moved(&self, path: &Path) -> PathBuf {
        inside(path, &self.root).map_or_else(|| path.to_path_buf(), |rest| self.alias.join(rest))
    }

    /// Kennung, die nur dieser Lauf bekommt.
    pub fn sid(&self) -> io::Result<String> {
        Sid::of_run(&self.alias)?.text()
    }
}

/// Der Rest von `path` unter `root`, ohne auf Groß- und Kleinschreibung zu achten.
fn inside(path: &Path, root: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    for want in root.components() {
        let part = parts.next()?;
        if !part.as_os_str().eq_ignore_ascii_case(want.as_os_str()) {
            return None;
        }
    }
    Some(parts.as_path().to_path_buf())
}

fn sweep(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = entry
            .path()
            .symlink_metadata()
            .and_then(|m| m.created())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > STALE));
        if old {
            forget(&entry.path());
        }
    }
}

/// Entfernt nur den Verweis. An einem echten Ordner mit Inhalt scheitert es.
fn forget(alias: &Path) {
    let _ = std::fs::remove_dir(alias);
}

/// Der gemeinsame Ordner eines Laufs. Verschwindet mit dem letzten Griff darauf.
pub(super) struct Room {
    _directory: OwnedHandle,
    alias: PathBuf,
}

impl Room {
    pub fn open(alias: PathBuf, names: &Names) -> io::Result<Self> {
        // Alles darin gehört dem Lauf. Hinein kommt nur, wer zur Gruppe gehört
        // und die Kennung des Laufs hat.
        const ENTER: &str = "0x2000f";
        let rules = Descriptor::parse(&format!(
            "D:P(A;;GA;;;{})(A;;{ENTER};;;{})(A;;{ENTER};;;{})",
            Sid::of_user()?.text()?,
            Sid::of_account(&names.group)?.text()?,
            Sid::of_run(&alias)?.text()?,
        ))?;
        let mut session = 0;
        // SAFETY: `session` nimmt das Ergebnis auf.
        check_bool(unsafe { ProcessIdToSessionId(std::process::id(), &mut session) })?;
        let mut name = wide(format!(
            r"\Sessions\BNOLINKS\{session}\msys-2.0S5-{:016x}",
            key(&alias.join(LIBRARY))
        ));
        let len = (name.len() - 1) * 2;
        let text = UNICODE_STRING {
            Length: len as u16,
            MaximumLength: len as u16 + 2,
            Buffer: name.as_mut_ptr(),
        };
        let about = ObjectAttributes {
            length: size_of::<ObjectAttributes>() as u32,
            root: std::ptr::null_mut(),
            name: &text,
            attributes: 0x40, // Groß- und Kleinschreibung egal
            security: rules.0,
            quality: std::ptr::null(),
        };
        let mut raw: HANDLE = std::ptr::null_mut();
        // SAFETY: `about` und alles, worauf es zeigt, lebt bis nach dem Aufruf.
        // Bei Erfolg gehört der Griff uns.
        let directory = unsafe {
            let status = NtCreateDirectoryObject(&mut raw, 0x000F_000F, &about);
            if status < 0 {
                let code = RtlNtStatusToDosError(status);
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            OwnedHandle::from_raw_handle(raw)
        };
        Ok(Self {
            _directory: directory,
            alias,
        })
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        forget(&self.alias);
    }
}

/// Wie Cygwin und damit Git Bash den Namen aus dem Pfad der Bibliothek berechnet
/// (`hash_path_name` in winsup/cygwin).
fn key(library: &Path) -> u64 {
    format!(r"\??\{}", library.display())
        .encode_utf16()
        .fold(0u64, |hash, unit| {
            let upper = char::from_u32(unit.into())
                .and_then(|c| {
                    let mut upper = c.to_uppercase();
                    upper.next().filter(|_| upper.next().is_none())
                })
                .map_or(u64::from(unit), |c| u64::from(u32::from(c)));
            upper
                .wrapping_add(hash << 6)
                .wrapping_add(hash << 16)
                .wrapping_sub(hash)
        })
}

#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: HANDLE,
    name: *const UNICODE_STRING,
    attributes: u32,
    security: *const std::ffi::c_void,
    quality: *const std::ffi::c_void,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateDirectoryObject(
        handle: *mut HANDLE,
        access: u32,
        about: *const ObjectAttributes,
    ) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn berechnet_den_namen_wie_git_bash() {
        // Aus einer Fehlermeldung von Git Bash 2.56 auf einem echten Rechner.
        let library = Path::new(r"C:\Program Files\Git\usr\bin\msys-2.0.dll");
        assert_eq!(key(library), 0x1888_ae32_e00d_56aa);
    }

    #[test]
    fn verlegt_nur_pfade_von_git() {
        let shell = Shell {
            root: r"C:\Program Files\Git".into(),
            alias: r"C:\a\1".into(),
        };
        let moved = |path: &str| shell.moved(Path::new(path));
        assert_eq!(
            moved(r"c:\program files\git\cmd"),
            PathBuf::from(r"C:\a\1\cmd")
        );
        assert_eq!(
            moved(r"C:\Program Files\GitHub CLI"),
            PathBuf::from(r"C:\Program Files\GitHub CLI")
        );
    }
}
