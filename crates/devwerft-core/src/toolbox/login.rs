//! Anmelden per Klick. Den Browser öffnet der Agent selbst, DEVwerft reicht nur
//! den Link und bei Bedarf den Code weiter. Zugangsdaten sieht es dabei nie: Der
//! Code gilt einmal, und die Anmeldung legt der Agent selbst ab.
//!
//! Läuft ohne Abschottung, weil der Agent hier seine eigene Anmeldung schreibt
//! und einen Browser öffnet. Einen Auftrag bekommt er nicht.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{ChildStdin, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use serde_json::Value;

use super::error::ToolboxError;
use crate::ecc::CommandRunner;
use crate::harness::{HarnessKind, resolve};
use crate::sandbox::{Tree, spawn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Signed {
    In,
    Out,
    /// Der Agent sagt es nicht. Dann hält DEVwerft niemanden auf.
    Unknown,
}

/// Fragt den Agenten selbst. Die Antwort kann die Mailadresse enthalten und
/// gehört in kein Protokoll.
pub fn signed_in(runner: &impl CommandRunner, agent: HarnessKind) -> Signed {
    let args: &[&str] = match agent {
        HarnessKind::Claude => &["auth", "status"],
        HarnessKind::Codex => &["login", "status"],
        _ => return Signed::Unknown,
    };
    let Ok(out) = runner.run(agent.program(), args) else {
        return Signed::Unknown;
    };
    if out.success {
        return Signed::In;
    }
    let out_now = match agent {
        HarnessKind::Claude => serde_json::from_str::<Value>(out.stdout.trim())
            .is_ok_and(|v| v["loggedIn"] == false || v["authMethod"] == "none"),
        _ => format!("{}{}", out.stdout, out.stderr)
            .to_lowercase()
            .contains("not logged in"),
    };
    if out_now {
        Signed::Out
    } else {
        Signed::Unknown
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginStatus {
    pub agent: HarnessKind,
    pub running: bool,
    /// Falls sich der Browser nicht von selbst öffnet.
    #[serde(skip)]
    pub link: Option<String>,
    pub has_link: bool,
    /// Nimmt einen Code an, wenn der Browser einen zeigt.
    pub takes_code: bool,
    pub done: bool,
    pub error: Option<String>,
}

/// Eine laufende Anmeldung. Endet mit dem Wert.
pub struct Login {
    state: Arc<Mutex<LoginStatus>>,
    tree: Arc<Tree>,
    input: Mutex<Option<ChildStdin>>,
}

impl Login {
    /// `usage`: bei Claude Code Abrechnung nach Verbrauch statt mit dem Abo.
    pub fn start(agent: HarnessKind, usage: bool) -> Result<Self, ToolboxError> {
        let args: &[&str] = match (agent, usage) {
            (HarnessKind::Claude, false) => &["auth", "login"],
            (HarnessKind::Claude, true) => &["auth", "login", "--console"],
            (HarnessKind::Codex, _) => &["login"],
            _ => return Err(ToolboxError::Unsupported(agent.label())),
        };
        let found = resolve(agent.program());
        let mut command = crate::process::command(&found.name);
        command
            .args(found.args(args.iter().map(|a| a.to_string())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let (mut child, tree) = spawn(&mut command).map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                ToolboxError::Broken(agent.label())
            } else {
                ToolboxError::from_io(&err, std::path::Path::new(agent.program()))
            }
        })?;
        let state = Arc::new(Mutex::new(LoginStatus {
            agent,
            running: true,
            link: None,
            has_link: false,
            takes_code: agent == HarnessKind::Claude,
            done: false,
            error: None,
        }));
        let input = child.stdin.take();
        let readers = [
            child.stdout.take().map(|o| watch(o, &state)),
            child.stderr.take().map(|e| watch(e, &state)),
        ];
        let ending = Arc::clone(&state);
        let tree = Arc::new(tree);
        let ended = Arc::clone(&tree);
        std::thread::spawn(move || {
            let ok = child.wait().is_ok_and(|status| status.success());
            // Ein Helfer kann die Ausgabe offen halten, deshalb nicht warten.
            drop(readers);
            // Den Stand der Anmeldung hebt die App noch lange auf.
            ended.release();
            let mut state = lock(&ending);
            state.running = false;
            state.done = ok;
            if !ok {
                state.error = Some(ToolboxError::Login.to_string());
            }
        });
        Ok(Self {
            state,
            tree,
            input: Mutex::new(input),
        })
    }

    pub fn status(&self) -> LoginStatus {
        lock(&self.state).clone()
    }

    /// Gibt den Code aus dem Browser weiter.
    pub fn code(&self, code: &str) -> Result<(), ToolboxError> {
        let code = code.trim();
        if code.is_empty() || code.chars().any(char::is_control) {
            return Err(ToolboxError::Login);
        }
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        input
            .as_mut()
            .and_then(|stdin| writeln!(stdin, "{code}").and_then(|()| stdin.flush()).ok())
            .ok_or(ToolboxError::Login)
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        if lock(&self.state).running {
            self.tree.kill();
        }
    }
}

fn lock(state: &Mutex<LoginStatus>) -> MutexGuard<'_, LoginStatus> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn watch(
    output: impl Read + Send + 'static,
    state: &Arc<Mutex<LoginStatus>>,
) -> std::thread::JoinHandle<()> {
    let state = Arc::clone(state);
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output);
        let mut line = Vec::new();
        while lines.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if let Some(link) = link_in(&String::from_utf8_lossy(&line)) {
                let mut state = lock(&state);
                state.has_link = true;
                state.link.get_or_insert(link);
            }
            line.clear();
        }
    })
}

/// Die erste Webadresse einer Zeile, ohne Steuerzeichen des Terminals.
fn link_in(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let link: String = line[start..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !c.is_control() && !"\"'<>".contains(*c))
        .collect();
    crate::url::url_host_strict(&link).map(|_| link)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecc::{CommandOutput, RunError};

    struct Says(bool, &'static str);
    impl CommandRunner for Says {
        fn run(&self, _: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
            Ok(CommandOutput {
                success: self.0,
                stdout: self.1.into(),
                stderr: String::new(),
            })
        }
    }

    #[test]
    fn nur_ein_klares_nein_zaehlt() {
        let claude = |ok, text| signed_in(&Says(ok, text), HarnessKind::Claude);
        assert_eq!(claude(true, "{}"), Signed::In);
        assert_eq!(claude(false, r#"{"loggedIn":false}"#), Signed::Out);
        assert_eq!(claude(false, r#"{"authMethod":"none"}"#), Signed::Out);
        assert_eq!(claude(false, "unknown command"), Signed::Unknown);
        let codex = |ok, text| signed_in(&Says(ok, text), HarnessKind::Codex);
        assert_eq!(codex(true, "Logged in using ChatGPT"), Signed::In);
        assert_eq!(codex(false, "Not logged in"), Signed::Out);
        assert_eq!(codex(false, "kaputt"), Signed::Unknown);
        assert_eq!(
            signed_in(&Says(false, ""), HarnessKind::Qwen),
            Signed::Unknown
        );
    }

    #[test]
    fn findet_den_link() {
        assert_eq!(
            link_in("Visit: https://claude.com/x?a=b&c=d#e \n").as_deref(),
            Some("https://claude.com/x?a=b&c=d#e")
        );
        assert_eq!(
            link_in("\u{1b}[4mhttps://auth.openai.com/o\u{1b}[0m").as_deref(),
            Some("https://auth.openai.com/o")
        );
        assert_eq!(link_in("Server auf http://localhost:1455"), None);
        assert_eq!(link_in("https://"), None);
    }
}
