//! Wo die Werkzeuge liegen und wie Programme sie finden.
//!
//! ```text
//! <ordner>/vorrang/git, node      steht im Suchpfad ganz vorn
//! <ordner>/ergaenzend/git, node   steht ganz hinten: Eigenes geht vor
//! <ordner>/npm                    Agenten und andere Pakete
//! <ordner>/vorher                 nur während eines Austauschs: das Alte
//! <ordner>/abgelehnt              neue Fassungen, die hier nicht liefen
//! ```

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::packages::Tool;
use super::swap;

static PLACES: OnceLock<Places> = OnceLock::new();

/// Die Ordner dieser App, sobald [`activate`] lief.
pub fn places() -> Option<&'static Places> {
    PLACES.get()
}

/// Nimmt die Ordner in den Suchpfad auf, auch solange es sie nicht gibt. Nur
/// ganz am Anfang von `main` aufrufen, solange es keinen zweiten Thread gibt.
pub fn activate(home: &Path) {
    activate_with(home, &usual_folders(home));
}

/// Wie [`activate`], aber mit anderen Ordnern der Hersteller. Tests nehmen
/// keine, sonst fänden sie die echten Programme des Rechners.
pub fn activate_with(home: &Path, usual: &[PathBuf]) {
    let places = PLACES.get_or_init(|| Places::in_home(home));
    swap::recover(&places.root);
    let old = std::env::var_os("PATH").unwrap_or_default();
    if let Some(path) = places.search_path(&old, usual) {
        // SAFETY: Laut Vertrag läuft noch kein zweiter Thread.
        unsafe { std::env::set_var("PATH", path) };
    }
}

/// Wohin die Hersteller installieren. Wer selbst installiert, soll die App
/// danach nicht neu starten müssen, und Programme aus dem Finder kennen unter
/// macOS nur die Ordner des Systems.
fn usual_folders(home: &Path) -> Vec<PathBuf> {
    let mut folders = vec![home.join(".local").join("bin")];
    if cfg!(windows) {
        let base = |name: &str, usual: PathBuf| std::env::var_os(name).map_or(usual, PathBuf::from);
        let programs = base("ProgramFiles", "C:\\Program Files".into());
        folders.push(programs.join("Git").join("cmd"));
        folders.push(programs.join("nodejs"));
        folders.push(base("APPDATA", home.join("AppData").join("Roaming")).join("npm"));
    } else if cfg!(target_os = "macos") {
        folders.push("/opt/homebrew/bin".into());
        folders.push("/usr/local/bin".into());
    }
    folders
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub root: PathBuf,
}

impl Places {
    /// Der Ordner steht in `sandbox::policy` als lesbar, Agenten brauchen ihn.
    pub fn in_home(home: &Path) -> Self {
        let root = if cfg!(windows) {
            home.join("AppData")
                .join("Local")
                .join("Programs")
                .join("DEVwerft-Werkzeuge")
        } else {
            home.join(".local").join("share").join("devwerft-werkzeuge")
        };
        Self { root }
    }

    fn first(&self) -> PathBuf {
        self.root.join("vorrang")
    }

    fn last(&self) -> PathBuf {
        self.root.join("ergaenzend")
    }

    pub(super) fn downloads(&self) -> PathBuf {
        swap::downloads(&self.root)
    }

    /// Wo ein Werkzeug liegt, `first`: vor allem anderen im Suchpfad.
    pub(super) fn home(&self, tool: Tool, first: bool) -> PathBuf {
        if first { self.first() } else { self.last() }.join(tool.program())
    }

    /// Räumt auf, was ein abgebrochener Versuch ausgepackt liegen ließ.
    /// Angefangene Downloads bleiben, sie gehen beim nächsten Mal weiter.
    pub(super) fn sweep(&self) {
        for entry in fs::read_dir(self.downloads())
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Eigener Ort für Pakete, die npm für alle Projekte installiert.
    pub fn packages(&self) -> PathBuf {
        self.root.join("npm")
    }

    /// Wo die Pakete selbst liegen, wie `npm root -g` mit unserem Ordner.
    pub(crate) fn modules(&self) -> PathBuf {
        modules_in(&self.packages())
    }

    pub(super) fn prepare(&self) -> io::Result<()> {
        fs::create_dir_all(self.downloads())?;
        fs::create_dir_all(self.packages())
    }

    /// `vorher`, dahinter und davor die eigenen Ordner. `None`: Es ändert sich
    /// nichts oder der Pfad lässt sich nicht bilden.
    pub fn search_path(&self, before: &OsStr, usual: &[PathBuf]) -> Option<OsString> {
        let known: Vec<PathBuf> = std::env::split_paths(before)
            .filter(|dir| !dir.as_os_str().is_empty())
            .collect();
        let first = programs(&self.first());
        let mut last = usual.to_vec();
        last.push(bin(&self.packages()));
        last.extend(programs(&self.last()));
        let fresh = |dir: &PathBuf| !known.contains(dir);
        let all: Vec<PathBuf> = first
            .into_iter()
            .filter(fresh)
            .chain(known.iter().cloned())
            .chain(last.into_iter().filter(fresh))
            .collect();
        (all != known)
            .then(|| std::env::join_paths(all).ok())
            .flatten()
    }

    /// Macht ein ausgepacktes Programm startklar und nennt seinen Ordner.
    pub(super) fn ready(&self, tool: Tool, unpacked: &Path) -> io::Result<PathBuf> {
        let source = only_folder(unpacked)?;
        match tool {
            Tool::Git if cfg!(unix) => wrap_git(&source)?,
            Tool::Git => {}
            Tool::Node => self.point_npm(&source)?,
        }
        Ok(source)
    }

    /// Legt ein ausgepacktes Programm an seinen Platz. Aufrufer halten
    /// `swap::lock(&self.root)` und beim Ersetzen eines bestehenden Ordners
    /// `crate::process::alone()`.
    pub(super) fn put(&self, tool: Tool, unpacked: &Path, first: bool) -> io::Result<()> {
        let source = self.ready(tool, unpacked)?;
        let place = self.home(tool, first);
        swap::swap(&self.root, &[(source, place)], || true).map(|_| ())
    }

    /// Ohne diese Angabe landeten Pakete im Ordner von Node.js, der nicht im
    /// Suchpfad steht und beim Erneuern verschwindet.
    fn point_npm(&self, node: &Path) -> io::Result<()> {
        let npm = modules_in(node).join("npm");
        fs::create_dir_all(&npm)?;
        // npm deutet in dieser Datei `\` als Zeichen davor, `/` geht überall.
        let prefix = self.packages().display().to_string().replace('\\', "/");
        fs::write(npm.join("npmrc"), format!("prefix={prefix}\n"))
    }

    /// Findet das System unter diesem Namen schon etwas, das nicht taugt?
    pub(super) fn is_shadowed(&self, tool: Tool) -> bool {
        found(tool.program(), &self.root).is_some()
    }

    pub(super) fn finds_apple_git(&self) -> bool {
        let path = std::env::var_os("PATH").unwrap_or_default();
        which("git", &path).is_some_and(|file| file == Path::new("/usr/bin/git"))
    }
}

/// Das erste Programm im Suchpfad, das nicht aus `own` kommt.
fn found(program: &str, own: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let others = std::env::split_paths(&path).filter(|dir| !dir.starts_with(own));
    which(program, &std::env::join_paths(others).ok()?)
}

pub(super) fn is_there(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| which(program, &path).is_some())
}

fn which(program: &str, path: &OsStr) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::split_paths(path)
        .flat_map(|dir| {
            endings
                .iter()
                .map(move |end| dir.join(format!("{program}{end}")))
        })
        .find(|file| file.symlink_metadata().is_ok())
}

/// Wo npm unter `prefix` die Pakete ablegt.
pub(super) fn modules_in(prefix: &Path) -> PathBuf {
    if cfg!(windows) {
        prefix.to_path_buf()
    } else {
        prefix.join("lib")
    }
    .join("node_modules")
}

/// Wo npm unter `prefix` die Programme ablegt.
pub(super) fn bin(prefix: &Path) -> PathBuf {
    if cfg!(windows) {
        prefix.to_path_buf()
    } else {
        prefix.join("bin")
    }
}

fn programs(area: &Path) -> [PathBuf; 2] {
    [area.join("git").join("cmd"), bin(&area.join("node"))]
}

/// Manche Archive stecken alles in einen Ordner, andere nicht.
fn only_folder(unpacked: &Path) -> io::Result<PathBuf> {
    let entries: Vec<PathBuf> = fs::read_dir(unpacked)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<io::Result<_>>()?;
    Ok(match entries.as_slice() {
        [only] if only.is_dir() => only.clone(),
        _ => unpacked.to_path_buf(),
    })
}

/// Dieses Git liegt nicht dort, wofür es gebaut wurde, und erfährt seine Ordner
/// aus der Umgebung. Sie gelten nur für diesen Aufruf, damit ein anderes Git auf
/// dem Rechner sie nie sieht.
fn wrap_git(git: &Path) -> io::Result<()> {
    let dir = git.join("cmd");
    fs::create_dir_all(&dir)?;
    let script = r#"#!/bin/sh
# Von DEVwerft angelegt (ADR-0104).
own=$(cd "$(dirname "$0")/.." && pwd)
export GIT_EXEC_PATH="$own/libexec/git-core"
export GIT_TEMPLATE_DIR="$own/share/git-core/templates"
export GIT_CONFIG_SYSTEM="${GIT_CONFIG_SYSTEM:-$own/etc/gitconfig}"
if [ -f "$own/ssl/cacert.pem" ]; then
  export PREFIX="$own"
  export GIT_SSL_CAINFO="${GIT_SSL_CAINFO:-$own/ssl/cacert.pem}"
fi
exec "$own/bin/git" "$@"
"#;
    let file = dir.join("git");
    fs::write(&file, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eigenes_geht_vor_und_nichts_steht_doppelt() {
        let places = Places {
            root: std::env::temp_dir().join("w"),
        };
        let old = std::env::join_paths(["a", "b"].map(PathBuf::from)).unwrap();
        let usual = [PathBuf::from("b"), PathBuf::from("c")];
        let path = places.search_path(&old, &usual).unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert!(dirs[0].starts_with(places.first()));
        assert!(dirs[1].starts_with(places.first()));
        assert_eq!(dirs[2..5], ["a", "b", "c"].map(PathBuf::from));
        assert!(dirs[5].starts_with(places.packages()));
        assert!(dirs[6].starts_with(places.last()));
        assert_eq!(dirs.len(), 8);
        // Ein zweiter Aufruf, etwa nach dem Neustart durch ein Update.
        assert_eq!(places.search_path(&path, &usual), None);
    }

    #[test]
    fn sucht_wie_das_system() {
        let dir = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "x.exe" } else { "x" };
        assert_eq!(which("x", dir.path().as_os_str()), None);
        fs::write(dir.path().join(name), "").unwrap();
        assert_eq!(
            which("x", dir.path().as_os_str()),
            Some(dir.path().join(name))
        );
    }
}
