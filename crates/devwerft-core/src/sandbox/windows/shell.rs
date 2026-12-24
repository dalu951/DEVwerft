//! Git Bash im Schutz. Ihre Programme sprechen sich über einen gemeinsamen
//! Ordner im Speicher von Windows ab, den nur der angemeldete Nutzer anlegen
//! darf, nicht das Konto des Agenten. Ohne ihn startet weder `bash` noch ein
//! Git-Hook.
//!
//! Sein Name hängt davon ab, wo die Programme liegen. Jeder Lauf bekommt deshalb
//! einen eigenen Platz: die wenigen Programme, auf die es ankommt, als feste
//! Verknüpfungen auf eine Kopie, alles andere als Verweis auf den Ordner von Git.
//! So teilt sich ein Agent weder mit dem Nutzer noch mit einem anderen Agenten
//! etwas.

use std::ffi::OsString;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{HANDLE, RtlNtStatusToDosError, UNICODE_STRING};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;

use super::account::Names;
use super::relay::Descriptor;
use super::sid::Sid;
use super::{check_bool, wide};

const LIBRARY: &str = r"usr\bin\msys-2.0.dll";
/// Nur diese Ordner müssen wirklich am eigenen Platz liegen.
const OWN: [&str; 3] = ["bin", "cmd", r"usr\bin"];
/// Mehr Läufe gleichzeitig bekommen keine Git Bash.
const PLACES: u32 = 64;

/// Der Ordner von Git für Windows, zu dem einer der Suchpfade gehört.
pub(in crate::sandbox) fn find<'a>(dirs: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    dirs.flat_map(|dir| dir.ancestors().take(4))
        .find(|dir| dir.join(LIBRARY).is_file() && dir.join(r"cmd\git.exe").is_file())
        .map(Path::to_path_buf)
}

/// Der Platz eines Laufs. Solange er lebt, gehört der Platz niemand anderem;
/// endet der Prozess, gibt Windows ihn frei.
pub(super) struct Place {
    root: PathBuf,
    own: PathBuf,
    _shared: OwnedHandle,
}

impl Place {
    /// Nimmt in `folder` den ersten freien Platz und richtet ihn beim ersten Mal ein.
    pub fn take(root: PathBuf, folder: &Path, names: &Names) -> io::Result<Self> {
        let stand = folder.join(stand(&root)?);
        for number in 0..PLACES {
            let own = stand.join(number.to_string());
            let Some(shared) = share(&own, names)? else {
                continue;
            };
            if !own.is_dir() {
                furnish(&root, &stand, &own)?;
                clear(folder, &stand);
            }
            return Ok(Self {
                root,
                own,
                _shared: shared,
            });
        }
        Err(io::Error::other(
            "Es laufen zu viele Agenten gleichzeitig für eigene Kopien von Git Bash.",
        ))
    }

    /// Ein Pfad im Ordner von Git, wie er an diesem Platz heißt.
    pub fn moved(&self, path: &Path) -> PathBuf {
        inside(path, &self.root).map_or_else(|| path.to_path_buf(), |rest| self.own.join(rest))
    }

    /// Lässt Programme diese Git Bash finden, nicht die des Nutzers.
    pub fn announce(&self, env: &mut Vec<(OsString, OsString)>) {
        for (name, value) in env.iter_mut() {
            if name.eq_ignore_ascii_case("PATH") {
                let dirs = std::env::split_paths(value).map(|dir| self.moved(&dir));
                if let Ok(joined) = std::env::join_paths(dirs) {
                    *value = joined;
                }
            }
        }
        // Agenten suchen sonst auch an festen Orten.
        let bash = self.own.join(r"bin\bash.exe");
        for name in [
            "CLAUDE_CODE_GIT_BASH_PATH",
            "OPENCODE_GIT_BASH_PATH",
            "KIMI_SHELL_PATH",
        ] {
            env.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
            env.push((name.into(), bash.clone().into()));
        }
    }

    /// Kennung, mit der dieser Lauf an seinen gemeinsamen Ordner kommt.
    pub fn sid(&self) -> io::Result<Sid> {
        Sid::of_place(&self.own)
    }
}

/// Kennzeichen dieser Fassung von Git: Nach einem Update entstehen neue Plätze.
fn stand(root: &Path) -> io::Result<String> {
    let about = root.join(LIBRARY).metadata()?;
    let changed = about.modified()?;
    let hash = Sha256::digest(format!("{}\0{}\0{changed:?}", root.display(), about.len()));
    Ok(hash[..6].iter().map(|b| format!("{b:02x}")).collect())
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

/// Baut den Platz daneben auf und schiebt ihn erst fertig an seine Stelle.
fn furnish(root: &Path, stand: &Path, own: &Path) -> io::Result<()> {
    std::fs::create_dir_all(stand)?;
    let copy = stand.join("kopie");
    if !copy.is_dir() {
        let build = tempfile::tempdir_in(stand)?;
        for dir in OWN {
            each_file(&root.join(dir), &build.path().join(dir), &|from, to| {
                std::fs::copy(from, to).map(|_| ())
            })?;
        }
        // Ein anderer Lauf darf schneller gewesen sein.
        if let Err(err) = std::fs::rename(build.path(), &copy)
            && !copy.is_dir()
        {
            return Err(err);
        }
    }
    let build = tempfile::tempdir_in(stand)?;
    for dir in OWN {
        each_file(&copy.join(dir), &build.path().join(dir), &|from, to| {
            std::fs::hard_link(from, to)
        })?;
    }
    for dir in ["", "usr"] {
        for entry in std::fs::read_dir(root.join(dir))? {
            let entry = entry?;
            let to = build.path().join(dir).join(entry.file_name());
            if entry.file_type()?.is_dir() && !to.exists() {
                junction::create(entry.path(), to)?;
            }
        }
    }
    std::fs::rename(build.keep(), own)
}

fn each_file(
    from: &Path,
    to: &Path,
    act: &impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            each_file(&entry.path(), &to, act)?;
        } else {
            act(&entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Entfernt Plätze früherer Fassungen von Git. Läuft dort noch etwas, bleibt es
/// beim Versuch.
fn clear(folder: &Path, stand: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path() != stand {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Legt den gemeinsamen Ordner eines Platzes an. `None`: Der Platz ist belegt.
fn share(own: &Path, names: &Names) -> io::Result<Option<OwnedHandle>> {
    // Hinein kommt nur, wer zur Gruppe gehört und die Kennung des Platzes hat.
    const ENTER: &str = "0x2000f";
    const TAKEN: i32 = 0xC000_0035_u32 as i32;
    let rules = Descriptor::parse(&format!(
        "D:P(A;;GA;;;{})(A;;{ENTER};;;{})(A;;{ENTER};;;{})",
        Sid::of_user()?.text()?,
        Sid::of_account(&names.group)?.text()?,
        Sid::of_place(own)?.text()?,
    ))?;
    let mut session = 0;
    // SAFETY: `session` nimmt das Ergebnis auf.
    check_bool(unsafe { ProcessIdToSessionId(std::process::id(), &mut session) })?;
    let mut name = wide(format!(
        r"\Sessions\BNOLINKS\{session}\msys-2.0S5-{:016x}",
        key(&own.join(LIBRARY))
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
    // SAFETY: `about` und alles, worauf es zeigt, lebt bis nach dem Aufruf. Bei
    // Erfolg gehört der Griff uns.
    unsafe {
        match NtCreateDirectoryObject(&mut raw, 0x000F_000F, &about) {
            TAKEN => Ok(None),
            status if status < 0 => {
                let code = RtlNtStatusToDosError(status);
                Err(io::Error::from_raw_os_error(code as i32))
            }
            _ => Ok(Some(OwnedHandle::from_raw_handle(raw))),
        }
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
        let git = Path::new(r"C:\Program Files\Git");
        let rest = |path: &str| inside(Path::new(path), git);
        assert_eq!(rest(r"c:\program files\git\cmd"), Some("cmd".into()));
        assert_eq!(rest(r"C:\Program Files\GitHub CLI"), None);
    }
}
