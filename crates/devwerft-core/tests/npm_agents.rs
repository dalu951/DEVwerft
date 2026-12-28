//! Agenten, die über npm installiert sind (ADR-0061), auf jedem System: Unter
//! Windows legt npm dafür `.cmd`-Dateien an. Hier schreibt das echte npm sie,
//! nur der Agent dahinter ist eine Attrappe, die ihre Argumente notiert.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use devwerft_core::ecc::SystemRunner;
use devwerft_core::harness::{
    Autonomy, HarnessCommand, HarnessKind, SessionProcess, SessionRequest, build_command, detect,
};

const VERSION: &str = "1.19.6";

/// Was `cmd.exe`, PowerShell oder eine Unix-Shell als Befehl läse, dazu alles,
/// was beim Zitieren leicht verloren geht.
const TASK: &str = concat!(
    "Zeile eins: Größe ändern – 日本 🚀\n",
    "\" & echo x> pwned.txt & \"\r\n",
    "& echo x> pwned.txt\n",
    "a | more > pwned.txt && echo x> pwned.txt || echo ^& ^\" %PATH% %~dp0 !PATH!\n",
    "$(echo x> pwned.txt) `echo x> pwned.txt` ; echo x> pwned.txt\n",
    "\n",
    "\tEnde mit \\\"Pfad\\\" C:\\neuer ordner\\",
);

const FAKE: &str = r#"#!/usr/bin/env node
const args = process.argv.slice(2);
if (args.includes("--version")) {
  console.log("1.19.6");
} else if (args[0] !== "debug") {
  require("node:fs").writeFileSync("args.json", JSON.stringify(args));
}
"#;

/// Installiert alle Agenten mit npm und liefert den Ordner der Befehle.
fn install(base: &Path) -> PathBuf {
    let package = base.join("agenten");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("agent.js"), FAKE).unwrap();
    let bin: serde_json::Map<String, serde_json::Value> = HarnessKind::ALL
        .iter()
        .map(|kind| (kind.program().to_string(), "agent.js".into()))
        .collect();
    let manifest = serde_json::json!({ "name": "agenten", "version": VERSION, "bin": bin });
    fs::write(package.join("package.json"), manifest.to_string()).unwrap();
    // Ein Ordner mit Leerzeichen, wie bei vielen Benutzernamen.
    let prefix = base.join("npm global");
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let out = Command::new(npm)
        .args(["install", "--global", "--offline", "--no-audit", "--prefix"])
        .arg(&prefix)
        .arg(&package)
        .output()
        .expect("npm fehlt");
    assert!(out.status.success(), "{out:?}");
    if cfg!(windows) {
        prefix
    } else {
        prefix.join("bin")
    }
}

fn command(kind: HarnessKind, dir: &Path, task: &str) -> HarnessCommand {
    build_command(&SessionRequest {
        harness: kind,
        workdir: dir.to_path_buf(),
        task: task.into(),
        autonomy: Autonomy::Autonomous,
        resume: None,
        ask: false,
        steerable: false,
        attachments: Default::default(),
    })
    .unwrap()
}

fn run(command: &HarnessCommand) -> std::io::Result<()> {
    let process = SessionProcess::start_command(command, |_| {})?;
    let since = Instant::now();
    while process.is_running() {
        assert!(since.elapsed() < Duration::from_secs(60), "endet nicht");
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Ein Test für alles, weil der Suchpfad für den ganzen Prozess gilt.
#[test]
fn agenten_aus_npm_werden_gefunden_und_bekommen_den_auftrag_unveraendert() {
    let base = tempfile::tempdir().unwrap();
    let bin = install(base.path());
    let path = std::env::var_os("PATH").unwrap();
    let dirs = std::iter::once(bin).chain(std::env::split_paths(&path));
    // SAFETY: Dieser Test ist der einzige in dieser Datei.
    unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };

    let mut wrong = Vec::new();
    for info in detect(&SystemRunner) {
        if info.version.as_deref() != Some(VERSION) {
            wrong.push(format!("{} gilt als nicht installiert", info.label));
        }
    }
    for kind in HarnessKind::ALL {
        let dir = base.path().join(kind.program());
        fs::create_dir(&dir).unwrap();
        let command = command(kind, &dir, TASK);
        if let Err(err) = run(&command) {
            wrong.push(format!("{} startet nicht: {err}", kind.label()));
            continue;
        }
        let got: Vec<String> = fs::read(dir.join("args.json"))
            .map(|raw| serde_json::from_slice(&raw).unwrap())
            .unwrap_or_default();
        // Der nachgebaute Agent führt kein Gespräch, dann gilt der Ausweg.
        let last = command.fallback.as_deref().unwrap_or(&command);
        if got != last.args {
            wrong.push(format!("{} bekam {got:#?}", kind.label()));
        }
        assert!(!dir.join("pwned.txt").exists(), "{}", kind.label());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    #[cfg(windows)]
    own_scripts_never_reach_the_shell(base.path());
}

/// Was DEVwerft in einer `.cmd`-Datei nicht erkennt, läuft weiter über
/// `cmd.exe`. Dort bleibt der Schutz von Rust: mehrere Zeilen lehnt er ab,
/// eine Zeile zitiert er so, dass kein Befehl daraus wird.
#[cfg(windows)]
fn own_scripts_never_reach_the_shell(base: &Path) {
    let bin = base.join("eigene");
    fs::create_dir(&bin).unwrap();
    fs::write(
        bin.join("claude.cmd"),
        "@echo off\r\necho x> lief.txt\r\necho %*> nul\r\n",
    )
    .unwrap();
    // Vor den Ordner von npm, der schon im Suchpfad steht.
    let path = std::env::var_os("PATH").unwrap();
    let dirs = std::iter::once(bin.clone()).chain(std::env::split_paths(&path));
    // SAFETY: wie oben.
    unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };
    let dir = base.join("projekt");
    fs::create_dir(&dir).unwrap();

    let err = run(&command(HarnessKind::Claude, &dir, TASK)).unwrap_err();
    assert!(err.to_string().contains("eigenes Startskript"), "{err}");
    assert!(!dir.join("lief.txt").exists());

    for line in TASK.lines().filter(|line| !line.trim().is_empty()) {
        let mut command = command(HarnessKind::Claude, &dir, line);
        command.args = vec![line.into()];
        run(&command).unwrap();
        assert!(fs::remove_file(dir.join("lief.txt")).is_ok(), "{line}");
        assert!(!dir.join("pwned.txt").exists(), "{line}");
    }

    let own = build_command(&SessionRequest {
        harness: HarnessKind::Codex,
        workdir: dir.clone(),
        task: "x".repeat(40_000),
        autonomy: Autonomy::ReadOnly,
        resume: None,
        ask: false,
        steerable: false,
        attachments: Default::default(),
    })
    .unwrap();
    let err = run(&own).unwrap_err();
    assert!(err.to_string().contains("zu lang für Windows"), "{err}");
}
