//! Erneuert, was DEVwerft selbst installiert hat (ADR-0118): Git, Node.js und
//! die Agenten in seinem Werkzeugordner. Programme des Nutzers fasst es nie an.
//!
//! Neue Fassungen kommen mit der App. Sie werden daneben geladen und
//! ausprobiert, und erst wenn nichts läuft, tauschen sie den Platz. Läuft das
//! Neue dort nicht, kommt das Alte zurück.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::Serialize;

use super::packages::version_of;
use super::place::{bin, modules_in};
use super::swap::{lock, swap};
use super::{
    AGENT_SPACE, AGENTS, Bundle, Event, Phase, RESERVE, Tool, Toolbox, ToolboxError, agent_package,
    name_of,
};
use crate::ecc::CommandRunner;
use crate::harness::HarnessKind;
use crate::models::local::{Net, free_space};
use crate::process::alone;
use crate::sandbox::{ending, finish};
use crate::storage::write_atomic;

/// So lange darf ein Programm für `--version` brauchen.
const TRY_LIMIT: Duration = Duration::from_secs(60);

/// Ein Programm in unserem Ordner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Own {
    /// `true`: Es steht im Suchpfad ganz vorn.
    Tool(Tool, bool),
    Agent(HarnessKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Freshness {
    Current,
    /// Diese App bringt eine neuere Fassung mit.
    Old,
    /// Die neuere lief auf diesem Rechner nicht, die alte blieb.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Held {
    pub label: &'static str,
    /// `None`: Es startet nicht mehr.
    pub version: Option<String>,
    pub wanted: String,
    pub freshness: Freshness,
}

struct Found {
    own: Own,
    held: Held,
}

impl<R: CommandRunner> Toolbox<'_, R> {
    /// Was DEVwerft hier installiert hat und wie aktuell es ist.
    pub fn held(&self) -> Vec<Held> {
        self.found().into_iter().map(|found| found.held).collect()
    }

    fn found(&self) -> Vec<Found> {
        let tools = [Tool::Git, Tool::Node].into_iter().flat_map(|tool| {
            [true, false]
                .into_iter()
                .filter(move |first| self.places.home(tool, *first).is_dir())
                .filter_map(move |first| {
                    let bundle = self.bundle(tool)?;
                    let version = self.tool_version(tool, &self.places.home(tool, first));
                    Some(self.compare(
                        Own::Tool(tool, first),
                        tool.label(),
                        version,
                        &bundle.version,
                    ))
                })
        });
        let agents = AGENTS.into_iter().filter_map(|agent| {
            let package = agent_package(agent)?;
            let name = name_of(&package);
            let dir = self.places.modules().join(name);
            dir.is_dir().then(|| {
                let version = package_version(&dir);
                self.compare(
                    Own::Agent(agent),
                    agent.label(),
                    version,
                    &package[name.len() + 1..],
                )
            })
        });
        tools.chain(agents).collect()
    }

    fn compare(
        &self,
        own: Own,
        label: &'static str,
        version: Option<String>,
        wanted: &str,
    ) -> Found {
        let old = version
            .as_deref()
            .is_none_or(|v| version_of(v) < version_of(wanted));
        let freshness = if !old {
            Freshness::Current
        } else if self.refusal(label, wanted).exists() {
            Freshness::Refused
        } else {
            Freshness::Old
        };
        Found {
            own,
            held: Held {
                label,
                version,
                wanted: wanted.to_string(),
                freshness,
            },
        }
    }

    /// Merkt sich, dass eine Fassung hier nicht läuft. Sonst lüde DEVwerft sie
    /// bei jedem Start neu.
    fn refusal(&self, label: &str, wanted: &str) -> PathBuf {
        self.places
            .root
            .join("abgelehnt")
            .join(format!("{label} {wanted}"))
    }

    /// Erneuert alles Veraltete. `again`: auch, was hier schon einmal nicht lief.
    /// `idle` sagt, ob gerade kein Agent arbeitet; sonst kommt
    /// [`ToolboxError::InUse`], und das Geladene bleibt für das nächste Mal.
    /// Eine Fassung, die nicht läuft, hält die anderen nicht auf.
    pub fn renew(
        &self,
        again: bool,
        idle: &dyn Fn() -> bool,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(Event),
    ) -> Result<(), ToolboxError> {
        let due: Vec<Found> = self
            .found()
            .into_iter()
            .filter(|found| match found.held.freshness {
                Freshness::Current => false,
                Freshness::Old => true,
                Freshness::Refused => again,
            })
            .collect();
        if due.is_empty() {
            return Ok(());
        }
        // Vorher fragen, damit nicht umsonst geladen wird.
        if !idle() || alone().is_none() {
            return Err(ToolboxError::InUse);
        }
        let root = &self.places.root;
        let io = |err| self.sort(err, root);
        self.places.prepare().map_err(io)?;
        let _lock = lock(root).map_err(io)?.ok_or(ToolboxError::InUse)?;
        self.places.sweep();
        self.room(&due)?;
        let mut refused = None;
        for Found { own, held } in &due {
            let done = match own {
                Own::Tool(tool, first) => self.renew_tool(*tool, *first, idle, stop, on),
                Own::Agent(agent) => self.renew_agent(*agent, idle, stop, on),
            };
            let mark = self.refusal(held.label, &held.wanted);
            match done {
                Ok(()) => {
                    let _ = fs::remove_file(mark);
                    crate::diagnostics::note("Eigenes Werkzeug erneuert");
                }
                Err(ToolboxError::Kept(label)) => {
                    write_atomic(&mark, b"").map_err(io)?;
                    crate::diagnostics::fault(
                        "Neue Fassung läuft nicht, die alte bleibt",
                        format!("{} {}", held.label, held.wanted),
                    );
                    refused = Some(ToolboxError::Kept(label));
                }
                Err(err) => return Err(err),
            }
        }
        refused.map_or(Ok(()), Err)
    }

    fn room(&self, due: &[Found]) -> Result<(), ToolboxError> {
        let needed: u64 = due
            .iter()
            .map(|found| match found.own {
                Own::Tool(tool, _) => self.bundle(tool).map_or(0, |b| b.size + b.unpacked),
                Own::Agent(_) => AGENT_SPACE,
            })
            .sum::<u64>()
            + RESERVE;
        match free_space(&self.places.root) {
            Some(free) if free < needed => Err(ToolboxError::NoSpace(needed - free)),
            _ => Ok(()),
        }
    }

    fn renew_tool(
        &self,
        tool: Tool,
        first: bool,
        idle: &dyn Fn() -> bool,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(Event),
    ) -> Result<(), ToolboxError> {
        let bundle = self
            .bundle(tool)
            .ok_or(ToolboxError::Unsupported(tool.label()))?;
        let net = Net {
            stop: Arc::clone(stop),
        };
        let fresh = self.fetch(bundle, &net, on)?;
        let source = self
            .places
            .ready(tool, fresh.path())
            .map_err(|err| self.sort(err, &self.places.root))?;
        let place = self.places.home(tool, first);
        let works = |home: &Path| self.tool_works(bundle, home);
        let done = self.exchange(
            tool.label(),
            idle,
            stop,
            || works(&source),
            &[(source.clone(), place.clone())],
            || works(&place),
        );
        if !matches!(done, Err(ToolboxError::InUse)) {
            let _ = fs::remove_file(self.places.downloads().join(bundle.file()));
        }
        done
    }

    fn renew_agent(
        &self,
        agent: HarnessKind,
        idle: &dyn Fn() -> bool,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(Event),
    ) -> Result<(), ToolboxError> {
        let package = agent_package(agent).ok_or(ToolboxError::Unsupported(agent.label()))?;
        let name = name_of(&package);
        let root = &self.places.root;
        on(Event::Phase(Phase::Agent, None));
        let fresh =
            tempfile::tempdir_in(self.places.downloads()).map_err(|err| self.sort(err, root))?;
        self.npm(&package, fresh.path(), stop)?;
        let live = self.places.packages();
        // Global Installiertes bringt alles, was es braucht, im eigenen Ordner mit.
        let mut moves = vec![(
            modules_in(fresh.path()).join(name),
            modules_in(&live).join(name),
        )];
        // Der Einstieg kann in jeder Fassung woanders liegen.
        for ending in ["", ".cmd", ".ps1"] {
            let file = format!("{}{ending}", agent.program());
            let new = bin(fresh.path()).join(&file);
            if new.symlink_metadata().is_ok() {
                moves.push((new, bin(&live).join(&file)));
            }
        }
        let works = |prefix: &Path| self.agent_works(agent, &package[name.len() + 1..], prefix);
        self.exchange(
            agent.label(),
            idle,
            stop,
            || works(fresh.path()),
            &moves,
            || works(&live),
        )
    }

    /// Probiert das Neue, wartet auf niemanden und tauscht.
    fn exchange(
        &self,
        label: &'static str,
        idle: &dyn Fn() -> bool,
        stop: &AtomicBool,
        before: impl FnOnce() -> bool,
        moves: &[(PathBuf, PathBuf)],
        after: impl FnOnce() -> bool,
    ) -> Result<(), ToolboxError> {
        let stopped = || stop.load(std::sync::atomic::Ordering::Relaxed);
        let works = before();
        // Beendet die App alle Programme, sagt das nichts über das Neue.
        if stopped() || ending() {
            return Err(ToolboxError::Stopped);
        }
        if !works {
            return Err(ToolboxError::Kept(label));
        }
        // Ab hier startet in der App nichts mehr, bis getauscht ist.
        let _alone = alone().ok_or(ToolboxError::InUse)?;
        if !idle() {
            return Err(ToolboxError::InUse);
        }
        match swap(&self.places.root, moves, after) {
            Ok(true) => Ok(()),
            Ok(false) if ending() => Err(ToolboxError::Stopped),
            Ok(false) => Err(ToolboxError::Kept(label)),
            // Unter Windows hält ein Programm, das außerhalb der App läuft,
            // seinen Ordner fest.
            Err(err) => {
                crate::diagnostics::fault("Werkzeug nicht ausgetauscht", err);
                Err(ToolboxError::InUse)
            }
        }
    }

    fn tool_works(&self, bundle: &Bundle, home: &Path) -> bool {
        let new = self
            .tool_version(bundle.tool, home)
            .is_some_and(|v| version_of(&v) >= version_of(&bundle.version));
        new && match bundle.tool {
            Tool::Git => true,
            // Ohne npm kommt kein Agent mehr auf den Rechner.
            Tool::Node => {
                let npm = modules_in(home).join("npm").join("bin").join("npm-cli.js");
                let args = [npm.display().to_string(), "--version".into()];
                output(&bundle.tool.file(home).display().to_string(), &args).is_some()
            }
        }
    }

    fn tool_version(&self, tool: Tool, home: &Path) -> Option<String> {
        let text = output(
            &tool.file(home).display().to_string(),
            &["--version".to_string()],
        )?;
        tool.version_in(&text)
    }

    fn agent_works(&self, agent: HarnessKind, wanted: &str, prefix: &Path) -> bool {
        let program = crate::harness::resolve_at(agent.program(), &bin(prefix));
        output(&program.name, &program.args(["--version".to_string()]))
            .is_some_and(|text| version_of(&text) >= version_of(wanted))
    }
}

/// Startet ein Programm unter seinem vollen Pfad, höchstens [`TRY_LIMIT`] lang.
fn output(program: &str, args: &[String]) -> Option<String> {
    let mut command = crate::process::command(program);
    command.args(args);
    let done = finish(command, None, TRY_LIMIT, &AtomicBool::new(false)).ok()?;
    let text = done.stdout.trim();
    (done.success && !text.is_empty()).then(|| text.to_string())
}

/// Aus der Beschreibung des Pakets, damit nachsehen nichts startet.
fn package_version(dir: &Path) -> Option<String> {
    let text = fs::read(dir.join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&text).ok()?;
    Some(json["version"].as_str()?.to_string())
}
