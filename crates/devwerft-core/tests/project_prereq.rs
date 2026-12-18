//! Verhaltenstests für die Voraussetzungen von Spielprojekten: Erkennung je
//! System und Installationspläne mit nachgebauten Programmen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use devwerft_core::ecc::{CommandOutput, CommandRunner, RunError};
use devwerft_core::project::{
    Host, InstallPlan, Os, Tool, check_prerequisites, distro_ids, install_plan, run_install,
};

/// Antwortet je Programm mit einer festen Ausgabe; unbekannte Programme fehlen.
#[derive(Default)]
struct FakeSystem {
    programs: HashMap<String, CommandOutput>,
    calls: RefCell<Vec<String>>,
}

impl FakeSystem {
    fn with(mut self, program: &str, stdout: &str) -> Self {
        self.programs.insert(
            program.into(),
            CommandOutput {
                success: true,
                stdout: stdout.into(),
                stderr: String::new(),
            },
        );
        self
    }

    fn failing(mut self, program: &str, stderr: &str) -> Self {
        self.programs.insert(
            program.into(),
            CommandOutput {
                success: false,
                stdout: String::new(),
                stderr: stderr.into(),
            },
        );
        self
    }
}

impl CommandRunner for FakeSystem {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        self.programs
            .get(program)
            .cloned()
            .ok_or_else(|| RunError::NotFound(program.into()))
    }
}

fn host(os: Os) -> Host {
    Host {
        os: Some(os),
        program_dirs: vec![PathBuf::from(r"C:\Program Files")],
        local_app_data: Some(PathBuf::from(r"C:\Users\nutzer\AppData\Local")),
        home: Some(PathBuf::from("/Users/nutzer")),
        distro: String::new(),
    }
}

fn nothing(_: &Path) -> bool {
    false
}

fn found(list: &[devwerft_core::project::Prerequisite], tool: Tool) -> bool {
    list.iter().find(|p| p.tool == tool).unwrap().found
}

#[test]
fn linux_mit_allem_ist_bereit() {
    let system = FakeSystem::default()
        .with("git", "git version 2.47.0\n")
        .with("python3", "Python 3.12.3\n")
        .with("bash", "GNU bash, version 5.2.21\nmore")
        .with("chromium", "Chromium 131.0\n");
    let list = check_prerequisites(&system, &host(Os::Linux), nothing);
    assert_eq!(list.len(), 4);
    assert!(list.iter().all(|p| p.found), "{list:?}");
    let python = list.iter().find(|p| p.tool == Tool::Python).unwrap();
    assert_eq!(python.detail.as_deref(), Some("Python 3.12.3"));
    assert_eq!(python.program.as_deref(), Some("python3"));
    let bash = list.iter().find(|p| p.tool == Tool::Bash).unwrap();
    assert_eq!(bash.detail.as_deref(), Some("GNU bash, version 5.2.21"));
}

#[test]
fn python_2_zaehlt_nicht() {
    // Python 2 schreibt die Version auf stderr; sie reicht nicht.
    let mut system = FakeSystem::default();
    system.programs.insert(
        "python".into(),
        CommandOutput {
            success: true,
            stdout: String::new(),
            stderr: "Python 2.7.18".into(),
        },
    );
    let list = check_prerequisites(&system, &host(Os::Linux), nothing);
    assert!(!found(&list, Tool::Python));
}

#[test]
fn browser_unter_linux_auch_als_snap() {
    let system = FakeSystem::default();
    let list = check_prerequisites(&system, &host(Os::Linux), |p: &Path| {
        p == Path::new("/snap/bin/chromium")
    });
    assert!(found(&list, Tool::Browser));
    assert!(!found(&list, Tool::Git));
}

#[test]
fn browser_unter_linux_als_google_chrome() {
    let system = FakeSystem::default().with("google-chrome-stable", "Google Chrome 131");
    let list = check_prerequisites(&system, &host(Os::Linux), nothing);
    let browser = list.iter().find(|p| p.tool == Tool::Browser).unwrap();
    assert_eq!(browser.program.as_deref(), Some("google-chrome-stable"));
}

#[test]
fn windows_sucht_git_bash_und_browser_im_dateisystem() {
    let system = FakeSystem::default().with("py", "Python 3.13.1");
    let edge = PathBuf::from(r"C:\Program Files")
        .join("Microsoft")
        .join("Edge")
        .join("Application")
        .join("msedge.exe");
    let bash = PathBuf::from(r"C:\Program Files")
        .join("Git")
        .join("bin")
        .join("bash.exe");
    let git = PathBuf::from(r"C:\Program Files")
        .join("Git")
        .join("cmd")
        .join("git.exe");
    let list = check_prerequisites(&system, &host(Os::Windows), |p: &Path| {
        p == edge || p == bash || p == git
    });
    assert!(list.iter().all(|p| p.found), "{list:?}");
    // Git ist noch nicht im PATH, wird aber mit vollem Pfad benutzt.
    let git_entry = list.iter().find(|p| p.tool == Tool::Git).unwrap();
    assert_eq!(git_entry.program.as_deref(), Some(git.to_str().unwrap()));
    // `bash` im PATH (WSL) wird unter Windows nicht gefragt.
    assert!(!system.calls.borrow().iter().any(|c| c.starts_with("bash")));
}

#[test]
fn macos_findet_chrome_im_programme_ordner() {
    let system = FakeSystem::default()
        .with("git", "git version 2.39")
        .with("python3", "Python 3.9.6")
        .with("bash", "GNU bash, version 3.2.57");
    let list = check_prerequisites(&system, &host(Os::MacOs), |p: &Path| {
        p == Path::new("/Users/nutzer/Applications/Chromium.app")
    });
    assert!(list.iter().all(|p| p.found), "{list:?}");
}

#[test]
fn nichts_fehlt_nichts_zu_tun() {
    let plan = install_plan(&FakeSystem::default(), &host(Os::Linux), &[]);
    assert_eq!(plan, InstallPlan::Nothing);
}

#[test]
fn ubuntu_installiert_ueber_pkexec_und_apt() {
    let system = FakeSystem::default()
        .with("pkexec", "pkexec version 124")
        .with("apt-get", "apt 2.7");
    let mut ubuntu = host(Os::Linux);
    ubuntu.distro = distro_ids("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n");
    assert_eq!(ubuntu.distro, "ubuntu debian");
    let plan = install_plan(&system, &ubuntu, &[Tool::Browser, Tool::Python]);
    let InstallPlan::Automatic { manager, commands } = plan else {
        panic!("automatisch erwartet");
    };
    assert_eq!(manager, "apt-get");
    assert_eq!(commands.len(), 1);
    assert_eq!(
        commands[0].display(),
        "pkexec apt-get install -y python3 chromium-browser"
    );
    assert_eq!(commands[0].tools, vec![Tool::Python, Tool::Browser]);
}

#[test]
fn arch_nimmt_pacman_paketnamen() {
    let system = FakeSystem::default()
        .with("pkexec", "")
        .with("pacman", "Pacman v7");
    let plan = install_plan(&system, &host(Os::Linux), &[Tool::Python, Tool::Browser]);
    let InstallPlan::Automatic { commands, .. } = plan else {
        panic!("automatisch erwartet");
    };
    assert_eq!(
        commands[0].display(),
        "pkexec pacman -S --needed --noconfirm python chromium"
    );
}

#[test]
fn linux_ohne_pkexec_braucht_den_menschen() {
    let system = FakeSystem::default().with("apt-get", "apt 2.7");
    let plan = install_plan(&system, &host(Os::Linux), &[Tool::Python]);
    let InstallPlan::Manual { hints } = plan else {
        panic!("manuell erwartet");
    };
    assert_eq!(hints.len(), 1);
    assert!(hints[0].starts_with("Python 3: https://www.python.org"));
}

#[test]
fn windows_installiert_git_bash_nur_einmal() {
    let system = FakeSystem::default().with("winget", "v1.9");
    let plan = install_plan(
        &system,
        &host(Os::Windows),
        &[Tool::Bash, Tool::Git, Tool::Python],
    );
    let InstallPlan::Automatic { manager, commands } = plan else {
        panic!("automatisch erwartet");
    };
    assert_eq!(manager, "winget");
    assert_eq!(commands.len(), 2);
    assert!(
        commands[0]
            .display()
            .starts_with("winget install --id Git.Git --exact")
    );
    assert_eq!(commands[0].tools, vec![Tool::Git, Tool::Bash]);
    assert!(commands[1].args.contains(&"Python.Python.3.13".to_string()));
}

#[test]
fn windows_ohne_winget_zeigt_quellen() {
    let plan = install_plan(&FakeSystem::default(), &host(Os::Windows), &[Tool::Bash]);
    let InstallPlan::Manual { hints } = plan else {
        panic!("manuell erwartet");
    };
    assert!(hints[0].contains("git-scm.com/download/win"));
}

#[test]
fn macos_trennt_formeln_und_cask() {
    let system = FakeSystem::default().with("brew", "Homebrew 4.4");
    let plan = install_plan(&system, &host(Os::MacOs), &[Tool::Browser, Tool::Python]);
    let InstallPlan::Automatic { commands, .. } = plan else {
        panic!("automatisch erwartet");
    };
    let lines: Vec<String> = commands.iter().map(|c| c.display()).collect();
    assert_eq!(
        lines,
        vec!["brew install python", "brew install --cask google-chrome"]
    );
}

#[test]
fn installation_bricht_beim_ersten_fehler_ab() {
    let system = FakeSystem::default().with("brew", "Homebrew 4.4");
    let plan = install_plan(&system, &host(Os::MacOs), &[Tool::Python]);
    assert!(run_install(&system, &plan).is_ok());
    assert!(
        system
            .calls
            .borrow()
            .contains(&"brew install python".to_string())
    );

    let failing = FakeSystem::default().failing("brew", "Error: no bottle\nError: python failed");
    let err = run_install(&failing, &plan).unwrap_err();
    assert_eq!(err.command, "brew install python");
    assert!(err.message.ends_with("python failed"), "{}", err.message);
}

#[test]
fn manueller_plan_fuehrt_nichts_aus() {
    let system = FakeSystem::default();
    let plan = InstallPlan::Manual { hints: vec![] };
    assert!(run_install(&system, &plan).is_ok());
    assert!(system.calls.borrow().is_empty());
}
