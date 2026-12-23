//! Voraussetzungen für Spielprojekte (ADR-0011): Git, Python 3, Bash und ein
//! Chromium-Browser. Devwerft erkennt sie und installiert Fehlendes auf Wunsch
//! mit dem Paketmanager des Systems. Nie über eine Shell: Programm und Argumente
//! gehen getrennt an das Betriebssystem.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ecc::{CommandOutput, CommandRunner, RunError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    Git,
    Python,
    Bash,
    Browser,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Git, Tool::Python, Tool::Bash, Tool::Browser];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Git => "Git",
            Tool::Python => "Python 3",
            Tool::Bash => "Bash",
            Tool::Browser => "Chrome, Edge oder Chromium",
        }
    }

    pub fn purpose(self) -> &'static str {
        match self {
            Tool::Git => "Lädt die Spielvorlage und verwaltet die Versionen",
            Tool::Python => "Liest die Projekteinstellungen des Spielstudios",
            Tool::Bash => "Führt die automatischen Prüfungen des Spielstudios aus",
            Tool::Browser => "Spielt Prototypen an und macht Bildschirmfotos davon",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// Was Devwerft über das System wissen muss, um Programme zu finden.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Host {
    pub os: Option<Os>,
    /// Windows: `%ProgramFiles%`, `%ProgramFiles(x86)%` und `%LOCALAPPDATA%\Programs`.
    pub program_dirs: Vec<PathBuf>,
    /// Windows: `%LOCALAPPDATA%` (Chrome installiert sich dort pro Benutzer).
    pub local_app_data: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// Linux: `ID` und `ID_LIKE` aus `/etc/os-release`, z. B. `ubuntu debian`.
    pub distro: String,
}

impl Host {
    pub fn current() -> Self {
        let os = Os::current();
        let env_path = |key: &str| std::env::var_os(key).map(PathBuf::from);
        let local_app_data = env_path("LOCALAPPDATA");
        let mut program_dirs: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .iter()
            .filter_map(|k| env_path(k))
            .collect();
        if let Some(local) = &local_app_data {
            program_dirs.push(local.join("Programs"));
        }
        program_dirs.dedup();
        let distro = if os == Os::Linux {
            std::fs::read_to_string("/etc/os-release")
                .map(|text| distro_ids(&text))
                .unwrap_or_default()
        } else {
            String::new()
        };
        Self {
            os: Some(os),
            program_dirs,
            local_app_data,
            home: env_path("HOME").or_else(|| env_path("USERPROFILE")),
            distro,
        }
    }

    fn os(&self) -> Os {
        self.os.unwrap_or_else(Os::current)
    }
}

/// `ID` und `ID_LIKE` aus dem Inhalt von `/etc/os-release`, kleingeschrieben.
pub fn distro_ids(os_release: &str) -> String {
    os_release
        .lines()
        .filter_map(|line| {
            line.strip_prefix("ID=")
                .or_else(|| line.strip_prefix("ID_LIKE="))
        })
        .map(|v| v.trim().trim_matches('"').to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Prerequisite {
    pub tool: Tool,
    pub label: &'static str,
    pub purpose: &'static str,
    pub found: bool,
    /// Version oder Fundort, wenn vorhanden.
    pub detail: Option<String>,
    /// Programm, mit dem das Werkzeug aufgerufen wird (Befehl oder voller Pfad).
    #[serde(skip)]
    pub program: Option<String>,
}

/// Prüft alle Voraussetzungen. `exists` prüft, ob eine Datei vorhanden ist.
pub fn check_prerequisites(
    runner: &impl CommandRunner,
    host: &Host,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Prerequisite> {
    Tool::ALL
        .iter()
        .map(|&tool| {
            let found = match tool {
                Tool::Git => find_git(runner, host, &exists),
                Tool::Python => find_python(runner, host),
                Tool::Bash => find_bash(runner, host, &exists),
                Tool::Browser => find_browser(runner, host, &exists),
            };
            let (detail, program) = match found {
                Some((detail, program)) => (Some(detail), Some(program)),
                None => (None, None),
            };
            Prerequisite {
                tool,
                label: tool.label(),
                purpose: tool.purpose(),
                found: program.is_some(),
                detail,
                program,
            }
        })
        .collect()
}

type Found = Option<(String, String)>;

fn first_line(output: &CommandOutput) -> String {
    let text = if output.stdout.trim().is_empty() {
        &output.stderr
    } else {
        &output.stdout
    };
    text.lines().next().unwrap_or("").trim().to_string()
}

fn version_of(runner: &impl CommandRunner, program: &str, args: &[&str]) -> Option<String> {
    match runner.run(program, args) {
        Ok(output) if output.success => Some(first_line(&output)),
        _ => None,
    }
}

fn find_path(exists: &impl Fn(&Path) -> bool, candidates: Vec<PathBuf>) -> Found {
    candidates
        .into_iter()
        .find(|p| exists(p))
        .map(|p| (p.display().to_string(), p.display().to_string()))
}

fn find_git(runner: &impl CommandRunner, host: &Host, exists: &impl Fn(&Path) -> bool) -> Found {
    if let Some(version) = version_of(runner, "git", &["--version"]) {
        return Some((version, "git".into()));
    }
    // Direkt nach einer Installation kennt der laufende Prozess den neuen PATH
    // unter Windows noch nicht.
    if host.os() == Os::Windows {
        let candidates = host
            .program_dirs
            .iter()
            .map(|d| d.join("Git").join("cmd").join("git.exe"))
            .collect();
        return find_path(exists, candidates);
    }
    None
}

fn find_python(runner: &impl CommandRunner, host: &Host) -> Found {
    let candidates: &[(&str, &[&str])] = match host.os() {
        Os::Windows => &[
            ("py", &["-3", "--version"]),
            ("python", &["--version"]),
            ("python3", &["--version"]),
        ],
        _ => &[("python3", &["--version"]), ("python", &["--version"])],
    };
    candidates.iter().find_map(|(program, args)| {
        version_of(runner, program, args)
            .filter(|v| v.starts_with("Python 3"))
            .map(|v| (v, program.to_string()))
    })
}

fn find_bash(runner: &impl CommandRunner, host: &Host, exists: &impl Fn(&Path) -> bool) -> Found {
    if host.os() == Os::Windows {
        // Die Hooks brauchen Git Bash; `bash` im PATH kann auch WSL sein.
        let candidates = host
            .program_dirs
            .iter()
            .map(|d| d.join("Git").join("bin").join("bash.exe"))
            .collect();
        return find_path(exists, candidates);
    }
    version_of(runner, "bash", &["--version"]).map(|v| (v, "bash".into()))
}

fn find_browser(
    runner: &impl CommandRunner,
    host: &Host,
    exists: &impl Fn(&Path) -> bool,
) -> Found {
    match host.os() {
        Os::Linux => [
            "chromium",
            "chromium-browser",
            "google-chrome",
            "google-chrome-stable",
            "microsoft-edge",
            "microsoft-edge-stable",
        ]
        .iter()
        .find_map(|program| {
            version_of(runner, program, &["--version"]).map(|v| (v, program.to_string()))
        })
        .or_else(|| find_path(exists, vec![PathBuf::from("/snap/bin/chromium")])),
        Os::MacOs => {
            let apps = ["Google Chrome.app", "Chromium.app", "Microsoft Edge.app"];
            let mut roots = vec![PathBuf::from("/Applications")];
            if let Some(home) = &host.home {
                roots.push(home.join("Applications"));
            }
            let candidates = roots
                .iter()
                .flat_map(|r| apps.iter().map(move |a| r.join(a)))
                .collect();
            find_path(exists, candidates)
        }
        Os::Windows => {
            let rel: [&[&str]; 3] = [
                &["Google", "Chrome", "Application", "chrome.exe"],
                &["Microsoft", "Edge", "Application", "msedge.exe"],
                &["Chromium", "Application", "chrome.exe"],
            ];
            let roots = host.program_dirs.iter().chain(host.local_app_data.iter());
            let candidates = roots
                .flat_map(|root| {
                    rel.iter()
                        .map(move |parts| parts.iter().fold(root.clone(), |acc, p| acc.join(p)))
                })
                .collect();
            find_path(exists, candidates)
        }
    }
}

/// Ein Installationsbefehl mit den Werkzeugen, die er nachrüstet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallCommand {
    pub program: String,
    pub args: Vec<String>,
    pub tools: Vec<Tool>,
}

impl InstallCommand {
    /// Lesbare Befehlszeile, nur zur Anzeige.
    pub fn display(&self) -> String {
        std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InstallPlan {
    /// Alles ist da.
    Nothing,
    /// Devwerft kann es selbst installieren.
    Automatic {
        manager: String,
        commands: Vec<InstallCommand>,
    },
    /// Kein passender Paketmanager: Der Mensch muss selbst installieren.
    Manual { hints: Vec<String> },
}

fn manual_hint(tool: Tool, os: Os) -> String {
    let source = match (tool, os) {
        (Tool::Git, Os::Windows) | (Tool::Bash, Os::Windows) => {
            "Git für Windows (bringt Git Bash mit): https://git-scm.com/download/win"
        }
        (Tool::Git, _) => "https://git-scm.com/downloads",
        (Tool::Python, _) => "https://www.python.org/downloads/",
        (Tool::Bash, _) => "über den Paketmanager deines Systems",
        (Tool::Browser, _) => "Google Chrome: https://www.google.com/chrome/",
    };
    format!("{}: {source}", tool.label())
}

fn available(runner: &impl CommandRunner, program: &str) -> bool {
    matches!(runner.run(program, &["--version"]), Ok(o) if o.success)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Plant die Installation der fehlenden Werkzeuge.
pub fn install_plan(runner: &impl CommandRunner, host: &Host, missing: &[Tool]) -> InstallPlan {
    let mut missing: Vec<Tool> = missing.to_vec();
    missing.sort_by_key(|t| Tool::ALL.iter().position(|x| x == t));
    missing.dedup();
    if missing.is_empty() {
        return InstallPlan::Nothing;
    }
    let os = host.os();
    let plan = match os {
        Os::Windows => windows_plan(runner, &missing),
        Os::MacOs => mac_plan(runner, &missing),
        Os::Linux => linux_plan(runner, host, &missing),
    };
    plan.unwrap_or_else(|| InstallPlan::Manual {
        hints: missing.iter().map(|t| manual_hint(*t, os)).collect(),
    })
}

fn windows_plan(runner: &impl CommandRunner, missing: &[Tool]) -> Option<InstallPlan> {
    if !available(runner, "winget") {
        return None;
    }
    let mut commands: Vec<InstallCommand> = Vec::new();
    for &tool in missing {
        let id = match tool {
            Tool::Git | Tool::Bash => "Git.Git",
            Tool::Python => "Python.Python.3.13",
            Tool::Browser => "Google.Chrome",
        };
        if let Some(existing) = commands
            .iter_mut()
            .find(|c| c.args.contains(&id.to_string()))
        {
            existing.tools.push(tool);
            continue;
        }
        let mut args = strings(&["install", "--id", id, "--exact", "--silent"]);
        args.extend(strings(&[
            "--accept-package-agreements",
            "--accept-source-agreements",
        ]));
        commands.push(InstallCommand {
            program: "winget".into(),
            args,
            tools: vec![tool],
        });
    }
    Some(InstallPlan::Automatic {
        manager: "winget".into(),
        commands,
    })
}

fn mac_plan(runner: &impl CommandRunner, missing: &[Tool]) -> Option<InstallPlan> {
    if !available(runner, "brew") {
        return None;
    }
    let formulae: Vec<(Tool, &str)> = missing
        .iter()
        .filter_map(|&t| match t {
            Tool::Git => Some((t, "git")),
            Tool::Python => Some((t, "python")),
            Tool::Bash => Some((t, "bash")),
            Tool::Browser => None,
        })
        .collect();
    let mut commands = Vec::new();
    if !formulae.is_empty() {
        let mut args = strings(&["install"]);
        args.extend(formulae.iter().map(|(_, f)| f.to_string()));
        commands.push(InstallCommand {
            program: "brew".into(),
            args,
            tools: formulae.iter().map(|(t, _)| *t).collect(),
        });
    }
    if missing.contains(&Tool::Browser) {
        commands.push(InstallCommand {
            program: "brew".into(),
            args: strings(&["install", "--cask", "google-chrome"]),
            tools: vec![Tool::Browser],
        });
    }
    Some(InstallPlan::Automatic {
        manager: "Homebrew".into(),
        commands,
    })
}

fn linux_plan(runner: &impl CommandRunner, host: &Host, missing: &[Tool]) -> Option<InstallPlan> {
    // Systempakete brauchen Administratorrechte; pkexec fragt grafisch nach.
    if !available(runner, "pkexec") {
        return None;
    }
    let ubuntu = host.distro.split_whitespace().any(|id| id == "ubuntu");
    let managers: [(&str, &[&str]); 4] = [
        ("apt-get", &["install", "-y"]),
        ("dnf", &["install", "-y"]),
        ("pacman", &["-S", "--needed", "--noconfirm"]),
        ("zypper", &["--non-interactive", "install"]),
    ];
    let (manager, base) = managers.iter().find(|(m, _)| available(runner, m))?;
    let package = |tool: Tool| -> &str {
        match (tool, *manager) {
            (Tool::Git, _) => "git",
            (Tool::Bash, _) => "bash",
            (Tool::Python, "pacman") => "python",
            (Tool::Python, _) => "python3",
            (Tool::Browser, "apt-get") if ubuntu => "chromium-browser",
            (Tool::Browser, _) => "chromium",
        }
    };
    let mut args = vec![manager.to_string()];
    args.extend(strings(base));
    args.extend(missing.iter().map(|t| package(*t).to_string()));
    Some(InstallPlan::Automatic {
        manager: manager.to_string(),
        commands: vec![InstallCommand {
            program: "pkexec".into(),
            args,
            tools: missing.to_vec(),
        }],
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{command} ist fehlgeschlagen: {message}")]
pub struct InstallError {
    pub command: String,
    pub message: String,
}

/// Führt einen automatischen Plan aus. Bricht beim ersten Fehler ab.
pub fn run_install(runner: &impl CommandRunner, plan: &InstallPlan) -> Result<(), InstallError> {
    let InstallPlan::Automatic { commands, .. } = plan else {
        return Ok(());
    };
    for command in commands {
        let args: Vec<&str> = command.args.iter().map(String::as_str).collect();
        let fail = |message: String| InstallError {
            command: command.display(),
            message,
        };
        match runner.run(&command.program, &args) {
            Ok(output) if output.success => {}
            Ok(output) => {
                let text = if output.stderr.trim().is_empty() {
                    output.stdout
                } else {
                    output.stderr
                };
                let tail: Vec<&str> = text.trim().lines().rev().take(3).collect();
                return Err(fail(tail.into_iter().rev().collect::<Vec<_>>().join("\n")));
            }
            Err(RunError::NotFound(p)) => {
                return Err(fail(format!("Programm nicht gefunden: {p}")));
            }
            Err(RunError::Io(m) | RunError::TimedOut(m)) => return Err(fail(m)),
        }
    }
    Ok(())
}
