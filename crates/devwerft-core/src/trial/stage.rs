//! Stellt das Produkt bereit: eine fertige Seite direkt, alles andere über
//! seinen Startbefehl. Der läuft abgeschottet in einer Kopie, damit der
//! Probelauf nie in echte Daten schreibt.

use std::fs;
use std::io::Read;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::model::{Fault, FaultKind, Unseen};
use super::serve::Server;
use crate::care::git_command;
use crate::process::HeldOutput;
use crate::publish::page_folder;
use crate::sandbox::{self, Job, Reach, Tree};
use crate::takeover::{is_taken, settings};
use crate::terminal::{PortWatcher, Script, detect};

const START_LIMIT: Duration = Duration::from_secs(90);
/// So lange darf der Server seine Adresse selbst nennen, bevor der
/// vorgegebene Anschluss gilt.
const ANNOUNCE: Duration = Duration::from_secs(5);
const MAX_LOG: usize = 6000;
const ORDER: [&str; 5] = ["start", "dev", "serve", "preview", "run"];

/// Warum es nichts zu sehen gibt.
pub(crate) enum Closed {
    Unseen(Unseen),
    Fault(Fault),
    Cancelled,
}

pub(crate) enum Stage {
    Page(Server),
    Program(Program),
}

impl Stage {
    /// `env` sind Zugangsschlüssel nur für das laufende Produkt (ADR-0129).
    ///
    /// Der Startbefehl geht vor, auch bei einer reinen Seite: So öffnet sie der
    /// Mensch, und ein kaputter Startserver fiele sonst niemandem auf.
    pub fn open(
        project: &Path,
        env: &[(String, String)],
        cancel: &AtomicBool,
    ) -> Result<Self, Closed> {
        let started = match start_script(project) {
            Some(script) => Program::start(project, &script, env, cancel).map(Self::Program),
            None => Err(Closed::Unseen(Unseen::NoPage)),
        };
        match (started, page_folder(project)) {
            (Err(Closed::Unseen(_)), Some(page)) => {
                Server::start(&page).map(Self::Page).map_err(unusable)
            }
            (started, _) => started,
        }
    }

    pub fn url(&self) -> String {
        match self {
            Self::Page(server) => server.url(),
            Self::Program(program) => program.url.clone(),
        }
    }
}

fn unusable(err: impl std::fmt::Display) -> Closed {
    Closed::Unseen(Unseen::Browser {
        message: err.to_string(),
    })
}

fn start_script(project: &Path) -> Option<Script> {
    detect(project)
        .into_iter()
        .filter(|s| s.dev_server)
        .min_by_key(|s| {
            ORDER
                .iter()
                .position(|n| *n == s.name)
                .unwrap_or(ORDER.len())
        })
}

pub(crate) struct Program {
    url: String,
    child: Child,
    tree: Tree,
    _copy: TempDir,
}

impl Drop for Program {
    fn drop(&mut self) {
        self.tree.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct Output {
    text: String,
    watcher: PortWatcher,
}

fn listen(mut from: impl Read + Send + 'static, output: &Arc<Mutex<Output>>) {
    let output = Arc::clone(output);
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        while let Ok(n @ 1..) = from.read(&mut buffer) {
            let chunk = String::from_utf8_lossy(&buffer[..n]).into_owned();
            let mut output = output.lock().unwrap_or_else(|e| e.into_inner());
            output.watcher.feed(&chunk);
            output.text.push_str(&chunk);
            if output.text.len() > 2 * MAX_LOG {
                let cut = output.text.ceil_char_boundary(output.text.len() - MAX_LOG);
                output.text.drain(..cut);
            }
        }
    });
}

impl Program {
    fn start(
        project: &Path,
        script: &Script,
        env: &[(String, String)],
        cancel: &AtomicBool,
    ) -> Result<Self, Closed> {
        let copy = tempfile::Builder::new()
            .prefix("devwerft-probe-")
            .tempdir()
            .map_err(unusable)?;
        let place = copy.path().join("produkt");
        copy_project(project, &place).map_err(unusable)?;
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|l| l.local_addr())
            .map_err(unusable)?
            .port();
        let found = crate::harness::resolve(&script.program);
        let mut args = script.args.clone();
        if is_taken(project) && runs_vite(script) {
            args.extend(["--", "--host", "127.0.0.1"].map(String::from));
        }
        let job = Job {
            program: &found.name,
            args: &found.args(args),
            workdir: &place,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        };
        let reach = Reach {
            serves: true,
            ..Reach::default()
        };
        let mut command = sandbox::command_reaching(&job, reach).map_err(unusable)?;
        command
            .envs(env.iter().map(|(name, value)| (name, value)))
            .env("PORT", port.to_string())
            // Damit hielte sich das Produkt für veröffentlicht und verschickte E-Mails (ADR-0140).
            .env_remove("PUBLIC_URL")
            // Der Startbefehl soll kein eigenes Fenster öffnen.
            .env("BROWSER", "none")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (mut child, tree) = sandbox::spawn(&mut command).map_err(unusable)?;
        let output = Arc::new(Mutex::new(Output::default()));
        if let Some(out) = child.stdout.take() {
            listen(out, &output);
        }
        if let Some(err) = child.stderr.take() {
            listen(err, &output);
        }
        let mut running = Self {
            url: String::new(),
            child,
            tree,
            _copy: copy,
        };
        running.url = running.wait(project, script, port, &output, cancel)?;
        Ok(running)
    }

    fn wait(
        &mut self,
        project: &Path,
        script: &Script,
        port: u16,
        output: &Mutex<Output>,
        cancel: &AtomicBool,
    ) -> Result<String, Closed> {
        let started = Instant::now();
        let answers = |port| {
            TcpStream::connect_timeout(
                &(Ipv4Addr::LOCALHOST, port).into(),
                Duration::from_millis(200),
            )
            .is_ok()
        };
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Closed::Cancelled);
            }
            let ended = self.child.try_wait().map_err(unusable)?;
            if ended.is_some() {
                // Die letzten Zeilen kommen kurz nach dem Ende an.
                std::thread::sleep(Duration::from_millis(200));
            }
            let (found, text) = {
                let output = output.lock().unwrap_or_else(|e| e.into_inner());
                (
                    output.watcher.found().map(str::to_string),
                    output.text.clone(),
                )
            };
            match ended {
                Some(status) if status.success() => {
                    return Err(Closed::Unseen(Unseen::NoPage));
                }
                Some(_) if !is_taken(project) && needs_setup(project) => {
                    return Err(Closed::Unseen(Unseen::NeedsSetup));
                }
                Some(_) => {
                    return Err(Closed::Fault(Fault {
                        kind: FaultKind::Start,
                        detail: format!(
                            "`{}` ended with an error in a fresh copy of the project, without \
                             ignored files such as databases:\n{}",
                            script.command,
                            text.trim()
                        ),
                    }));
                }
                None => {}
            }
            if let Some(url) = found {
                return Ok(url);
            }
            if started.elapsed() > ANNOUNCE && answers(port) {
                return Ok(format!("http://localhost:{port}/"));
            }
            if started.elapsed() > START_LIMIT {
                return Err(Closed::Unseen(Unseen::NoPage));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Baukästen öffnen ihren Server gern für das ganze Netz (`host: "::"`). Mit
/// echten Angaben soll er nur hier antworten, und ohne IPv6 startet er sonst nicht.
fn runs_vite(script: &Script) -> bool {
    script.program == "npm" && matches!(script.detail.trim(), "vite" | "vite dev")
}

/// Eigene Zugangsdaten liegen außerhalb von Git und kommen nicht mit: Ein
/// Klickweg könnte sonst in eine echte Datenbank schreiben.
fn needs_setup(project: &Path) -> bool {
    [".env", ".env.local"]
        .iter()
        .any(|f| project.join(f).is_file())
}

/// Alles, was zum Projekt gehört, dazu die installierten Bausteine und das
/// Gebaute. Nicht dabei sind sonstige ignorierte Dateien, etwa Datenbanken.
fn copy_project(project: &Path, to: &Path) -> std::io::Result<()> {
    let out = git_command(project, None)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .held_output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    fs::create_dir_all(to)?;
    let mut parts: Vec<PathBuf> = vec![PathBuf::new()];
    for path in String::from_utf8_lossy(&out.stdout).split('\0') {
        if path.is_empty() || path.starts_with(".devwerft/") {
            continue;
        }
        let from = project.join(path);
        if fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
            let target = to.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(from, target)?;
        }
        if path.ends_with("/package.json") {
            parts.extend(Path::new(path).parent().map(Path::to_path_buf));
        }
    }
    // Übernommenes zeigt ohne seine Angaben oft nur eine leere Seite. Klickwege
    // geht der Probelauf dort nicht (ADR-0127).
    if is_taken(project) {
        for name in settings(project) {
            fs::copy(project.join(&name), to.join(&name))?;
        }
    }
    for part in parts {
        for folder in ["node_modules", "dist", "build", ".next", ".output"] {
            let from = project.join(&part).join(folder);
            if fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir()) {
                copy_tree(&from, &to.join(&part).join(folder))?;
            }
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            // Paketmanager verlinken innerhalb von `node_modules`.
            #[cfg(unix)]
            if let Ok(link) = fs::read_link(entry.path())
                && link.is_relative()
            {
                let _ = std::os::unix::fs::symlink(link, target);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn project(files: &[(&str, &str)]) -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let done = Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(done.success());
        dir
    }

    fn open(dir: &TempDir) -> Result<Stage, Closed> {
        Stage::open(dir.path(), &[], &AtomicBool::new(false))
    }

    #[test]
    fn kopiert_ohne_eigene_daten() {
        let dir = project(&[
            (".gitignore", "data.db\n.env\nnode_modules/\n"),
            ("server.js", "1"),
            ("data.db", "echt"),
            (".env", "GEHEIM=1"),
            (".devwerft/roadmap.json", "{}"),
            ("node_modules/a/index.js", "1"),
            ("teil/package.json", "{}"),
            ("teil/node_modules/b/index.js", "1"),
        ]);
        let to = tempfile::tempdir().unwrap();
        let to = to.path().join("x");
        copy_project(dir.path(), &to).unwrap();
        for there in [
            "server.js",
            "node_modules/a/index.js",
            "teil/node_modules/b/index.js",
        ] {
            assert!(to.join(there).is_file(), "{there}");
        }
        for gone in ["data.db", ".env", ".devwerft"] {
            assert!(!to.join(gone).exists(), "{gone}");
        }
    }

    #[test]
    fn uebernommenes_bekommt_seine_angaben_und_bleibt_auf_dem_rechner() {
        let desk = tempfile::tempdir().unwrap();
        let original = desk.path().join("original");
        fs::create_dir(&original).unwrap();
        fs::write(original.join(".env"), "A=1").unwrap();
        let manifest = r#"{"scripts":{"dev":"vite","serve":"vite preview"}}"#;
        fs::write(original.join("package.json"), manifest).unwrap();
        let source = crate::takeover::Source::Folder { path: original };
        let copy = crate::takeover::bring(&source, desk.path(), "kopie", None).unwrap();
        let to = desk.path().join("probe");
        copy_project(&copy, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join(".env")).unwrap(), "A=1");
        let script = |name: &str| detect(&copy).into_iter().find(|s| s.name == name).unwrap();
        assert!(runs_vite(&script("dev")) && !runs_vite(&script("serve")));
    }

    #[test]
    fn fertige_seiten_gehen_auch_ohne_startbefehl() {
        let dir = project(&[("index.html", "<p>Hallo")]);
        assert!(matches!(open(&dir), Ok(Stage::Page(_))));
        // Endet er ohne Fehler und ohne Seite, zählt die Seite selbst.
        let dir = project(&[
            ("index.html", "<p>Hallo"),
            ("package.json", r#"{"scripts":{"start":"node -e 0"}}"#),
        ]);
        assert!(matches!(open(&dir), Ok(Stage::Page(_))));
        let dir = project(&[("main.py", "print(1)")]);
        assert!(matches!(open(&dir), Err(Closed::Unseen(Unseen::NoPage))));
    }

    #[test]
    fn startbefehl_geht_vor_der_fertigen_seite() {
        let dir = project(&[
            ("index.html", "<p>Hallo"),
            ("package.json", r#"{"scripts":{"start":"exit 1"}}"#),
        ]);
        let Err(Closed::Fault(fault)) = open(&dir) else {
            panic!("kein Fehler");
        };
        assert_eq!(fault.kind, FaultKind::Start);
    }

    #[test]
    fn startet_den_server_in_einer_kopie() {
        let server = r#"
const fs = require("fs");
fs.writeFileSync("spur.txt", "x");
const s = require("http").createServer((_, r) => r.end("da"));
s.listen(process.env.PORT, "127.0.0.1", () => console.log(`Läuft: http://localhost:${process.env.PORT}`));
"#;
        let dir = project(&[
            ("public/index.html", "<script>fetch('/api/liste')</script>"),
            ("package.json", r#"{"scripts":{"start":"node server.js"}}"#),
            ("server.js", server),
        ]);
        let stage = open(&dir).unwrap_or_else(|_| panic!("startet nicht"));
        assert!(matches!(stage, Stage::Program(_)));
        let port: u16 = stage
            .url()
            .trim_end_matches('/')
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok());
        assert!(!dir.path().join("spur.txt").exists());
        drop(stage);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    }

    #[test]
    fn gescheiterter_start_ist_ein_fehler_des_produkts() {
        let manifest =
            r#"{"scripts":{"start":"node -e \"console.error('kaputt'); process.exit(3)\""}}"#;
        let dir = project(&[("package.json", manifest), (".gitignore", ".env")]);
        let Err(Closed::Fault(fault)) = open(&dir) else {
            panic!("kein Fehler");
        };
        assert_eq!(fault.kind, FaultKind::Start);
        assert!(fault.detail.contains("kaputt"));
        // Mit eigenen Zugangsdaten liegt es vielleicht nur an deren Fehlen.
        fs::write(dir.path().join(".env"), "A=1").unwrap();
        assert!(matches!(
            open(&dir),
            Err(Closed::Unseen(Unseen::NeedsSetup))
        ));
    }
}
