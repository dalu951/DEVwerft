//! Die eigene Laufzeit: ein festes Ollama im Ordner der App, das ohne
//! Administratorrechte läuft, nur auf diesem Rechner antwortet und mit der App
//! endet. Ein vorhandenes Ollama bleibt, wie es ist.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::error::LocalError;
use super::net::Net;
use crate::sandbox::{Tree, is_secret, spawn};

/// Mit dieser Fassung ist die Modellliste erprobt. Beim Anheben Prüfsummen aus
/// `sha256sum.txt` der Veröffentlichung übernehmen.
pub const VERSION: &str = "0.40.25";
const RELEASES: &str = "https://github.com/ollama/ollama/releases/download";
/// Das erste Laden der Grafikbibliotheken dauert auf langsamen Platten.
const START_LIMIT: Duration = Duration::from_secs(60);

/// Ein Download der Laufzeit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub url: String,
    pub sha256: String,
    /// Größe des Downloads in Byte.
    pub size: u64,
    /// Größe nach dem Auspacken in Byte.
    pub unpacked: u64,
}

impl Package {
    /// Das Paket für dieses System, `None`: Es gibt keins.
    pub fn here() -> Option<Self> {
        Self::of(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn of(os: &str, arch: &str) -> Option<Self> {
        let (file, sha256, size, unpacked) = match (os, arch) {
            ("linux", "x86_64") => (
                "ollama-linux-amd64.tar.zst",
                "48dae470e2cf4a5d42d36dcf8a9364facef4bd277bf2a7a5e7518a9991d4ef99",
                1_756_992_961,
                2_800_000_000,
            ),
            ("linux", "aarch64") => (
                "ollama-linux-arm64.tar.zst",
                "cdc2e8b70f6550fc42979eafc2dc1b8d1d2ed9343f430660696bb0a81027c373",
                1_822_796_688,
                2_900_000_000,
            ),
            ("windows", "x86_64") => (
                "ollama-windows-amd64.zip",
                "200af8fb0c11526e1f35fff6302edd18908e571da77d30a228eeed49a73b0ec1",
                1_808_745_969,
                2_450_000_000,
            ),
            ("windows", "aarch64") => (
                "ollama-windows-arm64.zip",
                "52b7b14809a96b14f982600a73dac4d23b9d53bdda49ead6018ea0fdb8570d3a",
                466_513_638,
                630_000_000,
            ),
            ("macos", _) => (
                "ollama-darwin.tgz",
                "156f23311c9c6fe4c103f9f8dcbb9333856993d670991ab77205cfe23eadd988",
                195_338_844,
                650_000_000,
            ),
            _ => return None,
        };
        Some(Self {
            url: format!("{RELEASES}/v{VERSION}/{file}"),
            sha256: sha256.into(),
            size,
            unpacked,
        })
    }

    fn file(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }
}

pub struct Engine {
    root: PathBuf,
    port: u16,
    running: Mutex<Option<(Child, Tree)>>,
}

impl Engine {
    pub fn new(root: PathBuf, port: u16) -> Self {
        Self {
            root,
            port,
            running: Mutex::default(),
        }
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn programs(&self) -> PathBuf {
        self.root.join("ollama")
    }

    /// Ob die Fassung dieser App schon ausgepackt ist.
    pub fn is_current(&self) -> bool {
        program_in(&self.programs().join(VERSION)).is_some()
    }

    /// Lädt die Laufzeit, prüft sie und packt sie aus. Ältere Fassungen werden
    /// danach entfernt.
    pub fn install(
        &self,
        net: &Net,
        package: &Package,
        on_bytes: &mut dyn FnMut(u64),
        on_unpack: &mut dyn FnMut(),
    ) -> Result<(), LocalError> {
        if self.is_current() {
            return Ok(());
        }
        fs::create_dir_all(self.programs())?;
        let archive = self.root.join(package.file());
        net.download(
            &package.url,
            &archive,
            package.size,
            &package.sha256,
            on_bytes,
        )?;
        on_unpack();
        // Erst in einen Nebenordner, damit nie eine halbe Laufzeit startet.
        let fresh = tempfile::tempdir_in(self.programs())?;
        unpack(&archive, fresh.path())?;
        if program_in(fresh.path()).is_none() {
            return Err(LocalError::Start("Im Paket fehlt das Programm.".into()));
        }
        self.stop();
        for entry in fs::read_dir(self.programs())?.flatten() {
            if entry.path() != fresh.path() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let target = self.programs().join(VERSION);
        let fresh = fresh.keep();
        // Virenscanner halten neue Dateien unter Windows kurz fest.
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Err(err) = fs::rename(&fresh, &target) {
            if Instant::now() > deadline {
                let _ = fs::remove_dir_all(&fresh);
                return Err(err.into());
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        let _ = fs::remove_file(archive);
        Ok(())
    }

    /// Startet die Laufzeit, falls sie nicht schon antwortet, und wartet, bis
    /// sie bereit ist.
    pub fn wake(&self, net: &Net) -> Result<(), LocalError> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if running.is_none() {
            self.end_orphan();
        }
        if self.answers(net) {
            return Ok(());
        }
        let program = fs::read_dir(self.programs())
            .ok()
            .and_then(|entries| {
                entries
                    .flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .find_map(|e| program_in(&e.path()))
            })
            .ok_or_else(|| {
                LocalError::Start("Es ist nicht mehr da. Bitte das Modell neu einrichten.".into())
            })?;
        if let Some((mut child, tree)) = running.take() {
            tree.kill();
            let _ = child.wait();
        }
        let log = self.root.join("ollama.log");
        let mut command = Command::new(program);
        command
            .arg("serve")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&log)?);
        self.environment(&mut command)?;
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
        );
        let (mut child, tree) =
            spawn(&mut command).map_err(|e| LocalError::Start(e.to_string()))?;
        fs::write(self.pid_file(), child.id().to_string())?;
        let deadline = Instant::now() + START_LIMIT;
        loop {
            if self.answers(net) {
                *running = Some((child, tree));
                return Ok(());
            }
            let ended = child.try_wait().ok().flatten().is_some();
            if ended || net.stopped() || Instant::now() > deadline {
                tree.kill();
                let _ = child.wait();
                if net.stopped() {
                    return Err(LocalError::Stopped);
                }
                return Err(LocalError::Start(last_line(&log)));
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    fn answers(&self, net: &Net) -> bool {
        net.get(
            &format!("{}/api/version", self.address()),
            Duration::from_secs(2),
        )
        .is_ok_and(|v| v["version"].is_string())
    }

    fn environment(&self, command: &mut Command) -> Result<(), LocalError> {
        for (name, _) in std::env::vars_os() {
            let text = name.to_string_lossy();
            // Einstellungen für ein anderes Ollama gelten hier nicht, und
            // Zugangsdaten gehen es nichts an.
            if text.to_ascii_uppercase().starts_with("OLLAMA_") || is_secret(&text) {
                command.env_remove(&name);
            }
        }
        // Auch sein eigener Schlüssel und Verlauf bleiben im Ordner der App.
        let home = self.root.join("home");
        fs::create_dir_all(&home)?;
        command
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            // Nur dieser Rechner erreicht es.
            .env("OLLAMA_HOST", format!("127.0.0.1:{}", self.port))
            .env("OLLAMA_MODELS", self.root.join("models"))
            // Keine Modelle in der Cloud, keine Gespräche auf der Festplatte.
            .env("OLLAMA_NO_CLOUD", "1")
            .env("OLLAMA_KV_CACHE_DISK_SIZE", "0")
            // Agenten machen Pausen; das Laden dauert jedes Mal lange.
            .env("OLLAMA_KEEP_ALIVE", "30m")
            // Zwei Modelle zugleich passen selten in den Speicher.
            .env("OLLAMA_MAX_LOADED_MODELS", "1")
            .env("OLLAMA_NUM_PARALLEL", "1");
        Ok(())
    }

    pub fn stop(&self) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((mut child, tree)) = running.take() {
            tree.kill();
            let _ = child.wait();
        } else {
            self.end_orphan();
        }
        let _ = fs::remove_file(self.pid_file());
    }

    fn pid_file(&self) -> PathBuf {
        self.root.join("ollama.pid")
    }

    /// Stürzt die App ab, läuft Ollama unter Linux und macOS allein weiter und
    /// hält den Speicher besetzt. Unter Windows endet es mit der App.
    fn end_orphan(&self) {
        #[cfg(unix)]
        {
            let Some(pid) = fs::read_to_string(self.pid_file())
                .ok()
                .and_then(|text| text.trim().parse::<i32>().ok())
                .filter(|pid| *pid > 1)
            else {
                return;
            };
            let _ = fs::remove_file(self.pid_file());
            // Die Nummer kann inzwischen einem fremden Programm gehören.
            let ours = Command::new("ps")
                .args(["-ww", "-o", "args=", "-p", &pid.to_string()])
                .output()
                .is_ok_and(|out| {
                    String::from_utf8_lossy(&out.stdout)
                        .contains(&*self.programs().to_string_lossy())
                });
            if ours {
                // SAFETY: `kill` greift auf keinen Speicher zu. Ollama führt seine
                // eigene Prozessgruppe, dazu gehört auch das geladene Modell.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn program_in(dir: &Path) -> Option<PathBuf> {
    ["bin/ollama", "ollama", "ollama.exe"]
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

fn unpack(archive: &Path, target: &Path) -> Result<(), LocalError> {
    let file = BufReader::new(File::open(archive)?);
    let name = archive.to_string_lossy();
    // Beide Bibliotheken lehnen Pfade ab, die aus dem Zielordner führen.
    if name.ends_with(".zip") {
        zip::ZipArchive::new(file)
            .and_then(|mut zip| zip.extract(target))
            .map_err(|err| LocalError::Io(err.to_string()))?;
    } else if name.ends_with(".tgz") {
        tar::Archive::new(flate2::bufread::GzDecoder::new(file)).unpack(target)?;
    } else {
        tar::Archive::new(zstd::stream::read::Decoder::with_buffer(file)?).unpack(target)?;
    }
    Ok(())
}

fn last_line(log: &Path) -> String {
    fs::read_to_string(log)
        .ok()
        .and_then(|text| {
            text.lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|line| line.chars().take(300).collect())
        })
        .unwrap_or_else(|| "Es hat sich ohne Meldung beendet.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jedes_system_hat_sein_paket() {
        for (os, arch) in [
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
            ("windows", "aarch64"),
            ("macos", "aarch64"),
            ("macos", "x86_64"),
        ] {
            let package = Package::of(os, arch).unwrap();
            assert!(package.url.contains(VERSION));
            assert_eq!(package.sha256.len(), 64);
            assert!(package.unpacked > package.size);
        }
        assert_eq!(Package::of("freebsd", "x86_64"), None);
    }

    #[cfg(unix)]
    #[test]
    fn beendet_nur_das_eigene_ollama_nach_einem_absturz() {
        use std::os::unix::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(dir.path().into(), 1);
        let program = engine.programs().join("alt/ollama");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "sleep 60; true").unwrap();
        let start = |script: &Path| {
            let mut command = Command::new("sh");
            command.arg(script).process_group(0).spawn().unwrap()
        };

        let mut ours = start(&program);
        fs::write(engine.pid_file(), ours.id().to_string()).unwrap();
        engine.stop();
        assert!(!ours.wait().unwrap().success());
        assert!(!engine.pid_file().exists());

        let other = dir.path().join("fremd.sh");
        fs::write(&other, "sleep 60; true").unwrap();
        let mut foreign = start(&other);
        fs::write(engine.pid_file(), foreign.id().to_string()).unwrap();
        engine.stop();
        assert!(foreign.try_wait().unwrap().is_none());
        // SAFETY: `kill` greift auf keinen Speicher zu.
        unsafe { libc::kill(-(foreign.id() as i32), libc::SIGKILL) };
        foreign.wait().unwrap();
    }

    #[test]
    fn packt_alle_drei_formen_aus() {
        let dir = tempfile::tempdir().unwrap();
        let tar = |out: &mut dyn std::io::Write| {
            let mut builder = tar::Builder::new(out);
            let mut header = tar::Header::new_gnu();
            header.set_size(4);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "ollama", &b"test"[..])
                .unwrap();
            builder.finish().unwrap();
        };
        let mut plain = Vec::new();
        tar(&mut plain);
        fs::write(
            dir.path().join("a.tar.zst"),
            zstd::encode_all(&plain[..], 1).unwrap(),
        )
        .unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &plain).unwrap();
        fs::write(dir.path().join("a.tgz"), gz.finish().unwrap()).unwrap();
        let mut zip = zip::ZipWriter::new(File::create(dir.path().join("a.zip")).unwrap());
        zip.start_file("ollama", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, b"test").unwrap();
        zip.finish().unwrap();

        for name in ["a.tar.zst", "a.tgz", "a.zip"] {
            let target = dir.path().join(format!("{name}-aus"));
            fs::create_dir(&target).unwrap();
            unpack(&dir.path().join(name), &target).unwrap();
            assert!(program_in(&target).is_some(), "{name}");
        }
    }
}
