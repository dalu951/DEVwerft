//! Startet ein Produkt aus einem Baustein abgeschottet, mit eigenem Datenordner.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use crate::sandbox::{self, Job, Reach, Tree};
use crate::terminal::PortWatcher;

const START_LIMIT: Duration = Duration::from_secs(30);

/// Ein laufendes Produkt. Es endet mit diesem Wert.
pub(crate) struct Running {
    child: Child,
    tree: Tree,
    pub url: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.tree.kill();
        let _ = self.child.wait();
    }
}

pub(crate) enum Start {
    Running(Running),
    /// Es hat den Start selbst abgelehnt.
    Refused,
    Failed,
}

pub(super) fn job<'a>(dir: &'a Path, program: &'a str, args: &'a [String]) -> Job<'a> {
    Job {
        program,
        args,
        workdir: dir,
        harness: None,
        read_only: false,
        fenced: false,
        reads: &[],
    }
}

/// `env` sind Zugangsschlüssel nur für das laufende Produkt (ADR-0129).
/// `invite` lässt Konten auch ohne Einladung zu, sonst käme kein zweites hinein.
pub(crate) fn start(
    dir: &Path,
    data: &Path,
    host: &str,
    invite: bool,
    env: &[(String, String)],
    cancel: &AtomicBool,
) -> Start {
    let npm = crate::harness::resolve("npm");
    let args = npm.args(["run", "start"].map(String::from));
    let reach = Reach {
        serves: true,
        ..Reach::default()
    };
    let Ok(mut command) = sandbox::command_reaching(&job(dir, &npm.name, &args), reach) else {
        return Start::Failed;
    };
    command
        .envs(env.iter().map(|(name, value)| (name, value)))
        .env("PORT", "0")
        .env("HOST", host)
        .env("DATA_DIR", data)
        .env_remove("PUBLIC_URL")
        .env("OPEN_SIGN_UP", if invite { "yes" } else { "" })
        .env("npm_config_update_notifier", "false")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok((mut child, tree)) = sandbox::spawn(&mut command) else {
        return Start::Failed;
    };
    let (sender, address) = channel();
    if let Some(stdout) = child.stdout.take() {
        // Liest bis zum Ende mit, sonst bliebe das Produkt an vollen Puffern hängen.
        std::thread::spawn(move || {
            let mut watcher = PortWatcher::new();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(url) = watcher.feed(&format!("{line}\n")) {
                    let _ = sender.send(url);
                }
            }
        });
    }
    let mut running = Running {
        child,
        tree,
        url: String::new(),
    };
    let since = Instant::now();
    loop {
        match address.recv_timeout(Duration::from_millis(50)) {
            Ok(url) => {
                running.url = url.trim_end_matches('/').to_string();
                return Start::Running(running);
            }
            Err(RecvTimeoutError::Disconnected) => {
                let refused = running
                    .child
                    .wait()
                    .is_ok_and(|status| status.code().is_some_and(|code| code != 0));
                return if refused {
                    Start::Refused
                } else {
                    Start::Failed
                };
            }
            Err(RecvTimeoutError::Timeout) => {
                if since.elapsed() > START_LIMIT || cancel.load(Ordering::Relaxed) {
                    return Start::Failed;
                }
            }
        }
    }
}
