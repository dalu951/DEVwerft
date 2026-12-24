//! Der eine Weg, Links und Dateien im Browser oder im Standardprogramm des
//! Nutzers zu öffnen (ADR-0105). Unter Linux bekommt es dessen Umgebung: Mit den
//! Bibliotheken des AppImage startet auf neueren Systemen kein Browser.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

/// Öffnet einen Link im Browser.
pub fn link(url: &str) -> Result<(), String> {
    let url = crate::url::validate_link(url).map_err(|err| err.to_string())?;
    open(OsStr::new(url))
        .map_err(|err| format!("Der Browser ließ sich nicht öffnen ({err}). Die Adresse: {url}"))
}

/// Öffnet eine Datei oder einen Ordner mit dem Programm, das dafür eingestellt ist.
pub fn path(path: &Path) -> Result<(), String> {
    path.metadata()
        .and_then(|_| open(path.as_os_str()))
        .map_err(|err| {
            let path = path.display();
            format!("„{path}“ ließ sich nicht öffnen: {err}")
        })
}

#[cfg(target_os = "linux")]
fn open(target: &OsStr) -> io::Result<()> {
    linux::first_working(::open::commands(target))
}

#[cfg(not(target_os = "linux"))]
fn open(target: &OsStr) -> io::Result<()> {
    ::open::that_detached(target)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// So lange darf ein Startprogramm scheitern. Läuft es dann noch, ist es oft
    /// schon der Browser selbst.
    const PATIENCE: Duration = Duration::from_secs(2);

    /// Versucht `xdg-open` und seine Verwandten der Reihe nach.
    pub fn first_working(launchers: Vec<Command>) -> io::Result<()> {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for mut launcher in launchers {
            match start(&mut launcher) {
                Ok(()) => return Ok(()),
                // Dass die übrigen fehlen, erklärt nichts, wenn eines gescheitert ist.
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => last = err,
            }
        }
        Err(last)
    }

    fn start(launcher: &mut Command) -> io::Result<()> {
        crate::process::leave_package(launcher);
        let mut child = launcher
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Der Browser bleibt offen, wenn DEVwerft im Terminal beendet wird.
            .process_group(0)
            .spawn()?;
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            match child.try_wait()? {
                Some(status) if status.success() => return Ok(()),
                Some(status) => return Err(io::Error::other(status.to_string())),
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sh(script: &str) -> Command {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            command
        }

        #[test]
        fn nimmt_das_erste_startprogramm_das_funktioniert() {
            let dir = tempfile::tempdir().unwrap();
            let note = |name: &str| sh(&format!("touch '{}'", dir.path().join(name).display()));
            let missing = Command::new("gibt-es-nicht-4711");
            first_working(vec![missing, sh("exit 3"), note("b"), note("c")]).unwrap();
            assert!(dir.path().join("b").exists());
            assert!(!dir.path().join("c").exists(), "Zweimal geöffnet");
        }

        #[test]
        fn wartet_nicht_auf_den_browser() {
            let begin = Instant::now();
            first_working(vec![sh("sleep 20")]).unwrap();
            assert!(begin.elapsed() < Duration::from_secs(10));
        }

        #[test]
        fn nennt_den_grund_wenn_keines_funktioniert() {
            let missing = || Command::new("gibt-es-nicht-4711");
            let err = first_working(vec![sh("exit 3"), missing()]).unwrap_err();
            assert!(err.to_string().contains('3'), "{err}");
            let err = first_working(vec![missing()]).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::NotFound);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oeffnet_nur_webadressen() {
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "--help", ""] {
            assert!(link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn sagt_welche_datei_fehlt() {
        let err = path(Path::new("gibt/es/nicht.html")).unwrap_err();
        assert!(err.contains("nicht.html"), "{err}");
    }
}
