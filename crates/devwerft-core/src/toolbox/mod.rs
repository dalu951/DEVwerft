//! Vom leeren Rechner zum arbeitenden Agenten (ADR-0104): Git, Node.js und der
//! Agent landen ohne Administratorrechte in einem eigenen Ordner im
//! Benutzerordner. Was schon da ist, bleibt und hat Vorrang.
//!
//! Der Suchpfad kennt die Ordner ab dem Start der App, auch solange sie leer
//! sind. Deshalb gilt Neues sofort und ohne Neustart.

mod error;
mod login;
mod packages;
mod place;
mod renew;
mod swap;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;

pub use error::ToolboxError;
pub use login::{Login, LoginStatus, Signed, signed_in};
pub use packages::{Bundle, Tool, agent_package, agent_page};
pub use place::{Places, activate, activate_with, places};
pub use renew::{Freshness, Held};

use crate::ecc::{CommandRunner, RunError};
use crate::harness::{HarnessKind, resolve};
use crate::models::local::{Net, free_space, unpack};
use crate::sandbox::finish;

/// Platz, der danach noch frei sein soll.
const RESERVE: u64 = 1_000_000_000;
/// So viel belegt ein Agent samt Zwischenspeicher von npm ungefähr.
const AGENT_SPACE: u64 = 700_000_000;
const NPM_LIMIT: Duration = Duration::from_secs(20 * 60);

/// Ältestes Node.js, mit dem die Einrichtung läuft.
const NODE_MIN: u32 = 18;

/// Agenten, die DEVwerft selbst installiert und anmeldet.
pub const AGENTS: [HarnessKind; 2] = [HarnessKind::Claude, HarnessKind::Codex];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Condition {
    Ready,
    Missing,
    /// Vorhanden, aber zu alt.
    Old,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    pub tool: Tool,
    pub condition: Condition,
    pub version: Option<String>,
    /// Größe des Downloads in Byte, 0: nichts zu laden oder kein Paket.
    pub download: u64,
    /// Kein Paket für dieses System, nur die Seite des Herstellers hilft.
    pub manual: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Download,
    Unpack,
    Agent,
    Setup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// `tool` ist leer, wenn es um den Agenten geht.
    Phase(Phase, Option<Tool>),
    Bytes(u64, u64),
}

/// Alles, was sich in Tests austauschen lässt.
pub struct Toolbox<'a, R: CommandRunner> {
    pub places: Places,
    pub bundles: Vec<Bundle>,
    pub runner: &'a R,
}

impl<'a, R: CommandRunner> Toolbox<'a, R> {
    pub fn new(places: Places, runner: &'a R) -> Self {
        Self {
            places,
            bundles: Bundle::here(),
            runner,
        }
    }

    fn bundle(&self, tool: Tool) -> Option<&Bundle> {
        self.bundles.iter().find(|b| b.tool == tool)
    }

    pub fn parts(&self) -> Vec<Part> {
        [Tool::Git, Tool::Node]
            .into_iter()
            .map(|tool| self.part(tool))
            .collect()
    }

    fn part(&self, tool: Tool) -> Part {
        let version = self.version(tool);
        let condition = match &version {
            None => Condition::Missing,
            Some(v) if tool == Tool::Node && major(v) < NODE_MIN => Condition::Old,
            Some(_) => Condition::Ready,
        };
        let bundle = self.bundle(tool);
        Part {
            tool,
            download: match condition {
                Condition::Ready => 0,
                _ => bundle.map_or(0, |b| b.size),
            },
            manual: bundle.is_none(),
            condition,
            version,
        }
    }

    fn version(&self, tool: Tool) -> Option<String> {
        // Ohne die Entwicklerwerkzeuge von Apple ist `git` dort nur ein
        // Platzhalter, der bei jedem Aufruf ein Fenster öffnet.
        if cfg!(target_os = "macos") && tool == Tool::Git && self.places.finds_apple_git() {
            let there = self.runner.run("/usr/bin/xcode-select", &["-p"]);
            if !there.is_ok_and(|out| out.success) {
                return None;
            }
        }
        let out = self.runner.run(tool.program(), &["--version"]).ok()?;
        out.success.then(|| tool.version_in(&out.stdout)).flatten()
    }

    /// Holt, was fehlt, und danach den Agenten. Was schon da ist, bleibt.
    pub fn install(
        &self,
        agent: HarnessKind,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(Event),
    ) -> Result<(), ToolboxError> {
        let package = agent_package(agent).ok_or(ToolboxError::Unsupported(agent.label()))?;
        let has_agent = self.has(agent.program());
        self.bring(if has_agent { 0 } else { AGENT_SPACE }, stop, on)?;
        if !has_agent {
            on(Event::Phase(Phase::Agent, None));
            self.npm(&package, &self.places.packages(), stop)?;
            if !self.has(agent.program()) {
                return Err(ToolboxError::Broken(agent.label()));
            }
        }
        Ok(())
    }

    /// Nur Git und Node.js, etwa für jemanden, der schon einen Agenten hat.
    pub fn install_tools(
        &self,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(Event),
    ) -> Result<(), ToolboxError> {
        self.bring(0, stop, on)
    }

    /// `more`: Platz, den danach noch etwas anderes braucht.
    fn bring(
        &self,
        more: u64,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(Event),
    ) -> Result<(), ToolboxError> {
        let bundles = self
            .parts()
            .into_iter()
            .filter(|part| part.condition != Condition::Ready)
            .map(|part| {
                self.bundle(part.tool)
                    .ok_or(ToolboxError::Unsupported(part.tool.label()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.places
            .prepare()
            .map_err(|err| self.sort(err, &self.places.root))?;
        let needed = bundles.iter().map(|b| b.size + b.unpacked).sum::<u64>() + more;
        if let Some(free) = free_space(&self.places.root)
            && needed > 0
            && free < needed + RESERVE
        {
            return Err(ToolboxError::NoSpace(needed + RESERVE - free));
        }
        let net = Net {
            stop: Arc::clone(stop),
        };
        // Nur unter derselben Sperre wie `renew` austauschen (ADR-0118).
        let _lock = if bundles.is_empty() {
            None
        } else {
            Some(
                swap::lock(&self.places.root)
                    .map_err(|err| self.sort(err, &self.places.root))?
                    .ok_or(ToolboxError::Busy)?,
            )
        };
        for bundle in bundles {
            let fresh = self.fetch(bundle, &net, on)?;
            // Ein Programm, das zu alt ist oder nicht startet, steht im Suchpfad vor
            // unserem. Nur dann kommt unseres davor.
            let shadowed = self.places.is_shadowed(bundle.tool);
            let replaces = self
                .places
                .home(bundle.tool, shadowed)
                .symlink_metadata()
                .is_ok();
            {
                let _alone = if replaces {
                    Some(crate::process::alone().ok_or(ToolboxError::InUse)?)
                } else {
                    None
                };
                self.places
                    .put(bundle.tool, fresh.path(), shadowed)
                    .map_err(|err| self.sort(err, &self.places.root))?;
            }
            let _ = std::fs::remove_file(self.places.downloads().join(bundle.file()));
            if self.part(bundle.tool).condition != Condition::Ready {
                return Err(ToolboxError::Broken(bundle.tool.label()));
            }
        }
        Ok(())
    }

    fn has(&self, program: &str) -> bool {
        self.runner
            .run(program, &["--version"])
            .is_ok_and(|out| out.success)
    }

    /// Lädt ein Archiv und packt es daneben aus, damit nie ein halbes Programm im
    /// Suchpfad liegt.
    fn fetch(
        &self,
        bundle: &Bundle,
        net: &Net,
        on: &mut dyn FnMut(Event),
    ) -> Result<tempfile::TempDir, ToolboxError> {
        on(Event::Phase(Phase::Download, Some(bundle.tool)));
        let archive = self.places.downloads().join(bundle.file());
        net.download(
            &bundle.url,
            &archive,
            bundle.size,
            &bundle.sha256,
            &mut |done| on(Event::Bytes(done, bundle.size)),
        )
        .map_err(|err| ToolboxError::from_net(err, &self.places.root))?;
        on(Event::Phase(Phase::Unpack, Some(bundle.tool)));
        let io = |err| self.sort(err, &self.places.root);
        let fresh = tempfile::tempdir_in(self.places.downloads()).map_err(io)?;
        if bundle.file().ends_with(".exe") {
            // Das portable Git packt sich selbst aus.
            let mut command = crate::process::command(&archive);
            command
                .arg("-y")
                .arg(format!("-o{}", fresh.path().display()));
            let done = finish(command, None, NPM_LIMIT, &net.stop).map_err(io)?;
            if net.stopped() {
                return Err(ToolboxError::Stopped);
            }
            if !done.success {
                return Err(ToolboxError::Broken(bundle.tool.label()));
            }
        } else {
            unpack(&archive, fresh.path())
                .map_err(|err| ToolboxError::from_net(err, &self.places.root))?;
        }
        Ok(fresh)
    }

    fn npm(&self, package: &str, prefix: &Path, stop: &AtomicBool) -> Result<(), ToolboxError> {
        let args = [
            "install",
            "--global",
            "--prefix",
            &prefix.display().to_string(),
            "--no-fund",
            "--no-audit",
            // npm 12 führt sonst nicht aus, was das Programm an seinen Platz legt.
            &format!("--allow-scripts={}", name_of(package)),
            package,
        ]
        .map(String::from);
        let found = resolve("npm");
        let mut command = crate::process::command(&found.name);
        command.args(found.args(args));
        let done = finish(command, None, NPM_LIMIT, stop)
            .map_err(|err| self.sort(err, Path::new("npm")))?;
        if stop.load(Ordering::Relaxed) {
            return Err(ToolboxError::Stopped);
        }
        if done.stopped.is_some() {
            return Err(ToolboxError::Offline);
        }
        if done.success {
            return Ok(());
        }
        Err(ToolboxError::from_npm(
            &format!("{}\n{}", done.stdout, done.stderr),
            prefix,
        ))
    }

    fn sort(&self, err: std::io::Error, place: &Path) -> ToolboxError {
        ToolboxError::from_io(&err, place)
    }
}

/// `@anthropic-ai/claude-code@2.1.0` → `@anthropic-ai/claude-code`
fn name_of(package: &str) -> &str {
    match package.rfind('@') {
        Some(at) if at > 0 => &package[..at],
        _ => package,
    }
}

fn major(version: &str) -> u32 {
    version
        .split('.')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Der Ordner für Pakete, wenn der von npm nicht beschreibbar ist.
pub(crate) fn package_folder() -> Option<PathBuf> {
    place::places().map(Places::packages)
}

/// Macht aus dem Startfehler eines Programms einen Satz, der weiterhilft.
pub fn explain_missing(err: &RunError) -> String {
    match err {
        RunError::NotFound(program) => ToolboxError::missing(program),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecc::CommandOutput;

    struct MissingRunner;

    impl CommandRunner for MissingRunner {
        fn run(&self, program: &str, _args: &[&str]) -> Result<CommandOutput, RunError> {
            Err(RunError::NotFound(program.to_string()))
        }
    }

    #[test]
    fn namen_und_versionen() {
        assert_eq!(name_of("@openai/codex@0.180.0"), "@openai/codex");
        assert_eq!(name_of("@openai/codex"), "@openai/codex");
        assert_eq!(name_of("npm@11"), "npm");
        assert_eq!(major("26.15.1"), 26);
        assert_eq!(major("unlesbar"), 0);
    }

    #[test]
    fn bring_respektiert_swap_sperre() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::in_home(dir.path());
        places.prepare().unwrap();
        let _held = swap::lock(&places.root).unwrap().unwrap();
        let runner = MissingRunner;
        let bundle = |tool: Tool, version: &str| Bundle {
            tool,
            version: version.into(),
            url: "https://example.invalid/tool.tar.gz".into(),
            size: 1,
            unpacked: 1,
            sha256: "00".repeat(32),
        };
        let toolbox = Toolbox {
            places,
            bundles: vec![bundle(Tool::Git, "2.50.0"), bundle(Tool::Node, "22.0.0")],
            runner: &runner,
        };
        let err = toolbox.install_tools(&Arc::default(), &mut |_| {});
        assert_eq!(err, Err(ToolboxError::Busy));
    }
}
