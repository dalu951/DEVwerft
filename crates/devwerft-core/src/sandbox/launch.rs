//! Startet Programme abgeschottet. Einziger Einstieg für alles, was ein Agent
//! ist oder was ein Agent geschrieben hat.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::RwLock;

use serde::Serialize;

use super::detect::{Level, detect, must_replace, nests, separates_net};
use super::env::{cloud, is_own, is_withheld};
use super::net::{self, Filter};
#[cfg(any(target_os = "linux", windows))]
use super::policy::agent_config;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
use super::policy::{
    CLAUDE_SCRATCH, GitPlaces, Policy, PolicyInput, agent_config_dirs, needed_dirs,
    no_symlink_inside,
};
use super::policy::{project_of, transcripts};
use super::settings::SandboxStore;
use crate::harness::HarnessKind;

/// Ein Programmstart.
pub struct Job<'a> {
    pub program: &'a str,
    pub args: &'a [String],
    pub workdir: &'a Path,
    /// Agent, der startet. `None` für Tests und Builds des Projekts.
    pub harness: Option<HarnessKind>,
    /// Nur lesen, nichts ändern (Planung).
    pub read_only: bool,
    /// Der Agent darf Befehle ohne eigene Prüfung ausführen (ADR-0067). Er
    /// schreibt dann auch in seinen eigenen Ordnern nur den Verlauf dieses
    /// Projekts. Ohne volle Abschottung startet er gar nicht.
    pub fenced: bool,
    /// Weitere Ordner, die nur dieser Start lesen darf.
    pub reads: &'a [PathBuf],
}

/// Was ein Start im Netz braucht, falls das Projekt es einschränkt (ADR-0090).
#[derive(Debug, Clone, Copy, Default)]
pub struct Reach<'a> {
    /// Adresse des gewählten Modells.
    pub model: Option<&'a str>,
    /// Das Programm ist ein Server, den die App selbst aufruft.
    pub serves: bool,
}

/// Wo Einstellungen und Zwischenspeicher der Abschottung liegen.
#[derive(Debug, Clone)]
pub struct Sandbox {
    pub home: PathBuf,
    /// Datei mit den Einstellungen je Projekt.
    pub settings: PathBuf,
    /// Eigener Paket-Zwischenspeicher der Agenten.
    pub cache: PathBuf,
}

/// Überwacht Kimi Code seine Einstellungen auf Änderungen?
#[cfg(windows)]
const KIMI_WATCH: &str = "KIMI_CODE_WATCH";

static ACTIVE: RwLock<Option<Sandbox>> = RwLock::new(None);

/// Schaltet den Schutz für die ganze App ein. Ohne diesen Aufruf (Tests,
/// Werkzeuge) starten Programme unverändert.
pub fn configure(sandbox: Sandbox) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(sandbox);
}

fn active() -> Option<Sandbox> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Bereitet den Start vor, mit dem Schutz, der für dieses Projekt gilt. Der
/// Prozess führt danach seine eigene Prozessgruppe.
pub fn command(job: &Job<'_>) -> io::Result<Command> {
    command_reaching(job, Reach::default())
}

/// Wie [`command`], für Starts, die das Netz auf besondere Weise brauchen.
pub fn command_reaching(job: &Job<'_>, reach: Reach<'_>) -> io::Result<Command> {
    match active().filter(|s| s.applies(job.workdir)) {
        Some(sandbox) => sandbox.command_reaching(job, reach, detect()),
        None if job.fenced => Err(unfenced()),
        None => Ok(plain(job)),
    }
}

/// Wie gut die Abschottung Befehle auffängt, die niemand sonst prüft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fence {
    /// Alle Grenzen aus ADR-0043 halten, geprüft in `tests/fence.rs`.
    Full,
    /// Der Schutz ist an, lässt auf diesem System aber Lücken oder ist dort
    /// nicht nachgewiesen (Landlock, macOS, Windows).
    Partial,
    /// Für dieses Projekt ausgeschaltet.
    Off,
}

pub fn fence(workdir: &Path) -> Fence {
    if !active().is_some_and(|s| s.applies(workdir)) {
        Fence::Off
    } else if fences(detect()) && transcripts(&real(workdir)).is_some() {
        Fence::Full
    } else {
        Fence::Partial
    }
}

/// Ob dieser Rechner Agenten vom Netz trennen kann. Landlock kennt keine Namen
/// und sperrte auch Testserver im eigenen Rechner aus.
pub fn filters_net(level: Level) -> bool {
    level == Level::Full && separates_net()
}

/// Nur bubblewrap kann Teile erlaubter Ordner wieder sperren und leeren.
fn fences(level: Level) -> bool {
    cfg!(target_os = "linux") && level == Level::Full
}

fn unfenced() -> io::Error {
    io::Error::other(
        "Der volle Schutz ist nicht aktiv, deshalb darf der Agent hier keine Befehle ausführen.",
    )
}

/// Codex sperrt seine Befehle selbst ein. In Landlock, in Seatbelt und in
/// bubblewrap unter Ubuntu ab 24.04 lässt sich das nicht verschachteln; dort
/// übernimmt die Abschottung der App.
pub fn replaces_own_sandbox(workdir: &Path) -> bool {
    must_replace(detect(), nests()) && active().is_some_and(|s| s.applies(workdir))
}

fn plain(job: &Job<'_>) -> Command {
    let mut command = crate::process::command(job.program);
    command.args(job.args).current_dir(job.workdir);
    own_group(&mut command);
    command
}

/// Eigene Prozessgruppe, damit Anhalten auch die Kindprozesse beendet.
fn own_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// Eigene Sitzung (und damit Prozessgruppe): Der Agent kann keine Tasten in
/// das Terminal schicken, aus dem die App gestartet wurde.
#[cfg(unix)]
fn own_session(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` darf zwischen fork und exec aufgerufen werden.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

impl Sandbox {
    pub fn store(&self) -> SandboxStore {
        SandboxStore::new(&self.settings, real(&self.home))
    }

    fn applies(&self, workdir: &Path) -> bool {
        self.store().get(&project_of(&real(workdir))).enabled
    }

    /// Der Start mit einer bestimmten Stufe.
    pub fn command(&self, job: &Job<'_>, level: Level) -> io::Result<Command> {
        self.command_reaching(job, Reach::default(), level)
    }

    pub fn command_reaching(
        &self,
        job: &Job<'_>,
        reach: Reach<'_>,
        level: Level,
    ) -> io::Result<Command> {
        if job.fenced && !fences(level) {
            return Err(unfenced());
        }
        let filter = self.filter(job, reach);
        if filter.is_some() && !filters_net(level) {
            return Err(io::Error::other(
                "Für dieses Projekt sind nur bestimmte Ziele im Netz erlaubt, und das lässt sich \
                 auf diesem Rechner gerade nicht durchsetzen. Schalte die Einschränkung in den \
                 Einstellungen zum Schutz aus, wenn der Agent trotzdem starten soll.",
            ));
        }
        let mut command = match level {
            Level::Limited => plain(job),
            _ => self.confined(job, level, filter)?,
        };
        self.environment(&mut command, job, level);
        Ok(command)
    }

    /// Der Netzfilter für diesen Start, falls das Projekt einen verlangt.
    fn filter(&self, job: &Job<'_>, reach: Reach<'_>) -> Option<Filter> {
        let project = project_of(&real(job.workdir));
        let limited = self.store().get(&project).net.limited;
        // Im eigenen Netz unter Linux käme die App nicht an den Server heran.
        if !limited || (reach.serves && cfg!(target_os = "linux")) {
            return None;
        }
        let own = std::env::vars_os().filter_map(|(name, value)| {
            Some((name.into_string().ok()?, value.into_string().ok()?))
        });
        let harness = job.harness;
        let mut endpoints =
            net::own_endpoints(own, |name| harness.is_some_and(|h| is_own(name, h)));
        endpoints.extend(reach.model.and_then(net::endpoint));
        Some(Filter {
            store: self.store(),
            project,
            harness,
            endpoints,
        })
    }

    /// Gibt Werkzeuge und Anmeldungen der Agenten vorab frei. Beim ersten Mal
    /// dauert das bei großen Ordnern; sonst wartete darauf der erste Auftrag.
    #[cfg(windows)]
    pub fn prepare(&self) -> io::Result<()> {
        let Some(account) = super::windows::ready() else {
            return Ok(());
        };
        let workdir = real(&self.cache).join("tmp");
        std::fs::create_dir_all(&workdir)?;
        let program = std::env::current_exe()?;
        let kinds = HarnessKind::ALL.iter().copied().map(Some);
        for harness in std::iter::once(None).chain(kinds) {
            // Ordner von Agenten, die es hier nicht gibt, bleiben ungeboren.
            let known = harness.is_none_or(|h| {
                needed_dirs(h)
                    .iter()
                    .any(|dir| self.home.join(dir).exists())
            });
            if !known {
                continue;
            }
            let job = Job {
                program: "",
                args: &[],
                workdir: &workdir,
                harness,
                read_only: false,
                fenced: false,
                reads: &[],
            };
            super::windows::apply(&self.policy(&job, &program)?, &account, &real(&self.cache))?;
        }
        Ok(())
    }

    /// Zuletzt abgelehnte Ziele, die noch nicht erlaubt sind.
    pub fn blocked(&self, project: &Path) -> Vec<String> {
        let project = project_of(&real(project));
        let allowed = self.store().get(&project).net.hosts;
        let mut blocked = net::blocked(&project);
        blocked.retain(|host| !allowed.contains(host));
        blocked
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn confined(&self, job: &Job<'_>, level: Level, filter: Option<Filter>) -> io::Result<Command> {
        let program = find_program(job.program, job.workdir)?;
        let policy = self.policy(job, &program)?;
        #[cfg(target_os = "macos")]
        {
            let _ = level;
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command
                .arg("-p")
                .arg(super::seatbelt::profile(
                    &policy,
                    job.harness,
                    filter.is_some(),
                ))
                .arg(&program)
                .args(job.args)
                .current_dir(&policy.workdir);
            if let Some(filter) = filter {
                command.envs(net::environment(filter.listen()?));
            }
            own_session(&mut command);
            Ok(command)
        }
        #[cfg(target_os = "linux")]
        {
            let mut command;
            if level == Level::Full {
                command = crate::process::command("bwrap");
                if let Some(filter) = filter {
                    let link = net::namespace::Link::new()?;
                    command.args(link.arguments());
                    command.envs(net::environment(net::namespace::FILTER_PORT));
                    link.serve(&mut command, filter.ways())?;
                }
                command
                    .args(super::bwrap::arguments(
                        &policy,
                        &super::bwrap::root_links(),
                    ))
                    .arg(&program);
                own_session(&mut command);
            } else {
                command = crate::process::command(&program);
                own_session(&mut command);
                super::landlock::confine(&mut command, &policy)?;
            }
            command.args(job.args).current_dir(&policy.workdir);
            Ok(command)
        }
    }

    /// Unter einem eigenen Konto (ADR-0090).
    #[cfg(windows)]
    fn confined(
        &self,
        job: &Job<'_>,
        _level: Level,
        filter: Option<Filter>,
    ) -> io::Result<Command> {
        let account = super::windows::ready().ok_or_else(|| {
            io::Error::other("Der Schutz ist auf diesem Rechner nicht mehr eingerichtet.")
        })?;
        let program = find_program(job.program, job.workdir)?;
        std::fs::create_dir_all(self.temp())?;
        let mut policy = self.policy(job, &program)?;
        // Dieses Programm spielt auch unter dem anderen Konto noch eine Rolle.
        let own = std::env::current_exe()?;
        policy.grants.entry(own).or_insert(super::Access::Read);
        let git = git_root(&program);
        let places = real(&self.cache).with_file_name("agenten-git");
        if let Some(root) = &git {
            std::fs::create_dir_all(&places)?;
            let read = super::Access::Read;
            policy.grants.entry(places.clone()).or_insert(read);
            if root.starts_with(&policy.home) {
                policy.grants.entry(root.clone()).or_insert(read);
            }
        }
        let sids = super::windows::apply(&policy, &account, &real(&self.cache))?;
        let shell = git.as_deref().map(|root| (root, places.as_path()));
        let mut command =
            super::windows::relay(&program, job.args, &sids, filter.is_some(), shell)?;
        command.current_dir(&policy.workdir);
        if job.harness == Some(HarnessKind::Kimi) && std::env::var_os(KIMI_WATCH).is_none() {
            // Kimi Code wartet sonst auf eine Überwachung des Nutzerordners, die
            // der Schutz ablehnt, und beendet sich ohne Antwort.
            command.env(KIMI_WATCH, "0");
        }
        if let Some(filter) = filter {
            command.envs(net::environment(filter.listen()?));
        }
        Ok(command)
    }

    /// Ordner für Temporäres: An den des Nutzers kommt das andere Konto nicht.
    #[cfg(windows)]
    fn temp(&self) -> PathBuf {
        real(&self.cache).join("tmp")
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    fn confined(
        &self,
        job: &Job<'_>,
        _level: Level,
        _filter: Option<Filter>,
    ) -> io::Result<Command> {
        Ok(plain(job))
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    fn policy(&self, job: &Job<'_>, program: &Path) -> io::Result<Policy> {
        std::fs::create_dir_all(&self.cache)?;
        let home = real(&self.home);
        if let Some(harness) = job.harness {
            for dir in needed_dirs(harness) {
                let _ = std::fs::create_dir_all(home.join(dir));
            }
        }
        let workdir = dunce::canonicalize(job.workdir)?;
        if job.fenced && job.harness == Some(HarnessKind::Claude) {
            // In einem schreibgeschützten Ordner lässt sich nichts anlegen.
            for dir in CLAUDE_SCRATCH {
                std::fs::create_dir_all(home.join(dir))?;
            }
            let own = transcripts(&workdir).ok_or_else(unfenced)?;
            std::fs::create_dir_all(home.join(own))?;
        }
        // Damit ein Agent dort keine Hooks oder Einstellungen anlegt, die später
        // draußen laufen — auch in Arbeitskopien und Unterordnern eines Repos.
        if !job.read_only
            && let Some(common) = GitPlaces::find(&workdir).common
        {
            create_dir_if_missing(&common.join("hooks"), &common);
            #[cfg(any(target_os = "linux", windows))]
            create_file_if_missing(&common.join("config"), &common);
        }
        if !job.fenced
            && let Some(harness) = job.harness
        {
            for dir in agent_config_dirs(harness) {
                create_dir_if_missing(&home.join(dir), &home);
            }
            #[cfg(any(target_os = "linux", windows))]
            for file in agent_config(harness) {
                create_file_if_missing(&home.join(file), &home);
            }
        }
        let mut path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).map(|d| real(&d)).collect())
            .unwrap_or_default();
        // Eigene Zertifikate, z. B. hinter einem Firmen-Proxy.
        path.extend(
            ["NODE_EXTRA_CA_CERTS", "SSL_CERT_FILE", "REQUESTS_CA_BUNDLE"]
                .iter()
                .filter_map(std::env::var_os)
                .map(PathBuf::from),
        );
        let settings = self.store().get(&project_of(&workdir));
        Ok(Policy::build(&PolicyInput {
            home: &home,
            workdir: &workdir,
            harness: job.harness,
            cloud: cloud(job.harness, |n| std::env::var(n).ok()),
            read_only: job.read_only,
            fenced: job.fenced,
            folders: &settings.folders,
            reads: job.reads,
            cache: &real(&self.cache),
            path: &path,
            program,
        }))
    }

    /// Entfernt fremde Geheimnisse und lenkt Paket-Zwischenspeicher um. So
    /// kann ein Agent keine Pakete verändern, die der Nutzer später selbst
    /// ausführt.
    fn environment(&self, command: &mut Command, job: &Job<'_>, level: Level) {
        let cloud = cloud(job.harness, |n| std::env::var(n).ok());
        for (name, _) in std::env::vars_os() {
            if let Some(name) = name.to_str()
                && is_withheld(name, job.harness, cloud)
            {
                command.env_remove(name);
            }
        }
        // Eigene Sandboxen (Docker, Seatbelt) der Agenten lassen sich hier
        // nicht verschachteln.
        command.env("GEMINI_SANDBOX", "false");
        command.env("QWEN_SANDBOX", "false");
        command.env("DISABLE_AUTOUPDATER", "1");
        if level == Level::Limited {
            return;
        }
        let cache = real(&self.cache);
        for (name, dir) in [
            ("XDG_CACHE_HOME", "xdg"),
            ("npm_config_cache", "npm"),
            ("npm_config_store_dir", "pnpm"),
            ("YARN_CACHE_FOLDER", "yarn"),
            ("BUN_INSTALL_CACHE_DIR", "bun"),
            ("DENO_DIR", "deno"),
            ("PIP_CACHE_DIR", "pip"),
            ("UV_CACHE_DIR", "uv"),
            ("CARGO_HOME", "cargo"),
            ("GOCACHE", "go-build"),
            // Go hält hier auch fest, welche Prüfsummen es schon kennt.
            ("GOPATH", "go"),
            ("GOMODCACHE", "go-mod"),
            ("GOBIN", "go-bin"),
            ("GRADLE_USER_HOME", "gradle"),
            ("NUGET_PACKAGES", "nuget"),
        ] {
            command.env(name, cache.join(dir));
        }
        #[cfg(windows)]
        {
            for name in ["TEMP", "TMP"] {
                command.env(name, self.temp());
            }
            let n: usize = std::env::var("GIT_CONFIG_COUNT")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            let settings = [
                // Das Projekt gehört dem Nutzer, Git läuft hier aber unter einem
                // anderen Konto und lehnte es sonst ab.
                ("safe.directory", "*"),
                // Die Verschlüsselung von Windows gibt es im Schutz nicht.
                ("http.sslBackend", "openssl"),
            ];
            for (i, (key, value)) in settings.iter().enumerate() {
                command.env(format!("GIT_CONFIG_KEY_{}", n + i), key);
                command.env(format!("GIT_CONFIG_VALUE_{}", n + i), value);
            }
            command.env("GIT_CONFIG_COUNT", (n + settings.len()).to_string());
            if let Err(err) = super::crates::offer(&cache.join("cargo")) {
                crate::diagnostics::fault("Rust-Pakete fehlen im Schutz", err);
            }
        }
        // Schon geladene Browser weiter nutzen.
        for dir in [
            ".cache/ms-playwright",
            "Library/Caches/ms-playwright",
            "AppData/Local/ms-playwright",
        ] {
            let dir = self.home.join(dir);
            if dir.is_dir() && std::env::var_os("PLAYWRIGHT_BROWSERS_PATH").is_none() {
                command.env("PLAYWRIGHT_BROWSERS_PATH", dir);
            }
        }
    }
}

fn real(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn create_dir_if_missing(path: &Path, base: &Path) {
    if !no_symlink_inside(path, base) || path.symlink_metadata().is_ok() {
        return;
    }
    if path
        .parent()
        .is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
    {
        let _ = std::fs::create_dir(path);
    }
}

#[cfg(any(target_os = "linux", windows))]
fn create_file_if_missing(path: &Path, base: &Path) {
    if !no_symlink_inside(path, base) || path.symlink_metadata().is_ok() {
        return;
    }
    if !path
        .parent()
        .is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
    {
        return;
    }
    let content: &[u8] = match path.extension().and_then(|e| e.to_str()) {
        Some("json" | "jsonc") => b"{}\n",
        _ => b"",
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        let _ = io::Write::write_all(&mut file, content);
    }
}

/// Voller Pfad des Programms. Fehlt es, kommt derselbe Fehler wie beim
/// direkten Start, damit die Meldung verständlich bleibt.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn find_program(program: &str, workdir: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runs = |p: &Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    let found = if program.contains('/') {
        Some(workdir.join(program)).filter(|p| runs(p))
    } else {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .map(|dir| real(&dir).join(program))
                .find(|p| runs(p))
        })
    };
    found.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

/// Der Ordner von Git für Windows, falls es hier installiert ist.
#[cfg(windows)]
fn git_root(program: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .collect();
    super::windows::find_shell(std::iter::once(program).chain(dirs.iter().map(PathBuf::as_path)))
}

/// Wie Windows selbst sucht: Endungen aus `PATHEXT` dürfen fehlen.
#[cfg(windows)]
fn find_program(program: &str, workdir: &Path) -> io::Result<PathBuf> {
    let variants = |path: PathBuf| {
        let name = path.as_os_str().to_os_string();
        ["", ".exe", ".bat", ".cmd"].into_iter().map(move |end| {
            let mut name = name.clone();
            name.push(end);
            PathBuf::from(name)
        })
    };
    // Ein Name ohne Endung ist unter Windows kein Programm.
    let runs = |p: &PathBuf| p.extension().is_some() && p.is_file();
    let found = if program.contains(['/', '\\']) {
        variants(workdir.join(program)).find(runs)
    } else {
        std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .flat_map(|dir| variants(real(&dir).join(program)))
                .find(runs)
        })
    };
    found.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}
