//! OpenCode 1 und 2 sicher starten (ADR-0048). Ein nachgestelltes `opencode`
//! hält fest, womit es aufgerufen wird. Was die echten Versionen daraus
//! machen, prüft `examples/opencode_grenzen.rs`.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use devwerft_core::harness::{
    Autonomy, HarnessKind, SessionProcess, SessionRequest, build_command,
};
use serde_json::{Value, json};

struct Place {
    _dir: tempfile::TempDir,
    base: PathBuf,
    project: PathBuf,
}

struct Call {
    args: Vec<String>,
    config: Value,
    /// Datei, die über den Einstellungen des Projekts steht.
    rules: Value,
    pwd: String,
    password: String,
    server_password: String,
}

/// `version` ist die Ausgabe von `--version`, `agents` die von `debug config`
/// (Version 1) oder `debug agents` (Version 2).
fn place(version: &str, agents: &str) -> Place {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let project = base.join("proj");
    fs::create_dir_all(project.join(".git")).unwrap();
    fs::create_dir_all(base.join("neben")).unwrap();
    fs::write(base.join("version"), version).unwrap();
    fs::write(base.join("agents"), agents).unwrap();
    Place {
        _dir: dir,
        base,
        project,
    }
}

/// Aufträge haben Zeilen, Anführungszeichen und Zeichen, die `cmd.exe` deutet.
const TASK: &str = "Baue \"Suche\" für 100 % der Fälle\n\n- %PATH% & 'schnell'\n- <fertig> | ^";

impl Place {
    /// Unter Windows so, wie npm es anlegt: eine `.cmd`-Datei vor dem Skript.
    fn program(&self) -> &'static str {
        let fake = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/fake-opencode.mjs"
        );
        if !cfg!(windows) {
            return fake;
        }
        let bin = self.base.join("npm");
        fs::create_dir_all(&bin).unwrap();
        fs::copy(fake, bin.join("opencode.mjs")).unwrap();
        let shim = "@ECHO off\r\nSET \"_prog=node\"\r\n\
                    endLocal & \"%_prog%\"  \"%dp0%\\opencode.mjs\" %*\r\n";
        fs::write(bin.join("opencode.cmd"), shim).unwrap();
        Box::leak(bin.join("opencode").display().to_string().into_boxed_str())
    }

    fn run(&self, autonomy: Autonomy) -> Call {
        self.start(autonomy, false)
    }

    fn start(&self, autonomy: Autonomy, ask: bool) -> Call {
        let mut command = build_command(&SessionRequest {
            harness: HarnessKind::OpenCode,
            workdir: self.project.clone(),
            task: TASK.into(),
            autonomy,
            resume: None,
            ask,
            steerable: false,
            attachments: Default::default(),
        })
        .unwrap();
        command.program = self.program();
        SessionProcess::start_command(&command, |_| {})
            .unwrap()
            .wait();
        let read = |name: &str| fs::read_to_string(self.base.join(name)).unwrap();
        Call {
            args: serde_json::from_str(&read("args")).unwrap(),
            config: serde_json::from_str(&read("config")).unwrap(),
            rules: serde_json::from_str(&read("rules")).unwrap(),
            pwd: read("pwd"),
            password: read("password"),
            server_password: read("server-password"),
        }
    }
}

fn denies(config: &Value, resource: &str) -> bool {
    config["policies"].as_array().is_some_and(|rules| {
        rules.contains(&json!({ "action": "tool.use", "resource": resource, "effect": "deny" }))
    })
}

#[test]
fn version_2_laeuft_ohne_gemeinsamen_dienst() {
    for version in ["opencode v2.6.7", "0.0.0-beta-17823", "unlesbar", ""] {
        let place = place(version, "");
        for autonomy in [Autonomy::ReadOnly, Autonomy::Careful, Autonomy::Autonomous] {
            let call = place.run(autonomy);
            assert_eq!(call.args[..2], ["run", "--standalone"], "{version}");
            assert_eq!(call.password, "");
            assert!(call.args.last().unwrap().ends_with(TASK), "{:?}", call.args);
        }
    }
    let one = place("1.19.6", "{}");
    let call = one.run(Autonomy::Careful);
    assert_eq!(call.args[..2], ["run", "--format"]);
    // Sonst hielte sie den Startordner der App für das Projekt.
    assert_eq!(call.pwd, one.project.display().to_string());
}

#[test]
fn version_2_bekommt_sperren_die_kein_projekt_aufhebt() {
    let place = place("opencode v2.6.7", "");
    let careful = place.run(Autonomy::Careful).rules;
    assert!(denies(&careful, "external_directory:*"));
    assert!(denies(&careful, "shell:*"));
    assert!(!denies(&careful, "edit:*"));
    let read = place.run(Autonomy::ReadOnly).rules;
    assert!(denies(&read, "external_directory:*"));
    assert!(denies(&read, "shell:*"));
    assert!(denies(&read, "edit:*"));
    let auto = place.run(Autonomy::Autonomous);
    assert_eq!(auto.rules, json!({}));
    assert!(auto.config.get("permission").is_none());
}

#[test]
fn version_1_sperrt_jeden_bekannten_agenten() {
    let place = place(
        "1.19.6",
        r#"{"agent":{"eigener":{"permission":{"bash":"allow"}}}}"#,
    );
    let careful = place.run(Autonomy::Careful).config;
    for agent in ["build", "plan", "general", "explore", "eigener"] {
        let rules = &careful["agent"][agent]["permission"];
        assert_eq!(rules["external_directory**"], "deny", "{agent}");
        assert_eq!(rules["bash**"], "deny", "{agent}");
        assert_eq!(rules["edit**"][".git/*"], "deny", "{agent}");
        assert!(rules["edit**"].get("*").is_none(), "{agent}");
    }
    let read = place.run(Autonomy::ReadOnly).config;
    assert_eq!(read["agent"]["eigener"]["permission"]["edit**"], "deny");
}

#[test]
fn version_1_ohne_agentenliste_startet_keine_unteragenten() {
    let place = place("1.19.6", "kaputt");
    let config = place.run(Autonomy::Careful).config;
    assert_eq!(config["agent"]["build"]["permission"]["task**"], "deny");
    assert_eq!(config["default_agent"], "build");
}

#[cfg(unix)]
#[test]
fn verweise_nach_draussen_sind_gesperrt() {
    let two = place("opencode v2.6.7", "");
    fs::create_dir_all(two.project.join("src")).unwrap();
    symlink(two.base.join("neben"), two.project.join("src/link")).unwrap();
    symlink(two.base.join("fehlt.txt"), two.project.join("lose")).unwrap();
    // Führt nur über einen anderen Verweis nach draußen.
    symlink("src", two.project.join("umweg")).unwrap();
    let config = two.run(Autonomy::Careful).rules;
    for path in ["src/link", "src/link/*", "lose", "umweg/*"] {
        assert!(denies(&config, &format!("edit:{path}")), "{path}");
    }

    let one = place("1.19.6", "{}");
    symlink(one.base.join("neben"), one.project.join("link")).unwrap();
    let config = one.run(Autonomy::Careful).config;
    assert_eq!(
        config["agent"]["build"]["permission"]["edit**"]["link/*"],
        "deny"
    );
}

#[cfg(unix)]
#[test]
fn verweise_im_projekt_bleiben_bearbeitbar() {
    let place = place("opencode v2.6.7", "");
    fs::create_dir_all(place.project.join("src")).unwrap();
    symlink("src", place.project.join("quelle")).unwrap();
    let config = place.run(Autonomy::Careful).rules;
    assert!(!denies(&config, "edit:quelle/*"));
    // Hier entstünde Code, der später ohne Rückfrage läuft.
    assert!(denies(&config, "edit:.git/*"));
    assert!(denies(&config, "edit:.opencode/*"));
    assert!(denies(&config, "edit:opencode.json*"));
}

/// Rückfragen über ACP (ADR-0082): Gefragt wird nur, wo sonst die Sperre stünde.
#[test]
fn version_2_fragt_auch_bei_agenten_des_projekts_nach() {
    let known = place("opencode v2.6.7", r#"[{"id":"build"},{"id":"eigener"}]"#);
    let careful = known.start(Autonomy::Careful, true);
    assert_eq!(careful.args, ["acp"]);
    for agent in ["build", "plan", "general", "eigener"] {
        let rules = &careful.config["agent"][agent]["permission"];
        assert_eq!(rules["shell**"], "ask", "{agent}");
        assert_eq!(rules["external_directory**"], "ask", "{agent}");
    }
    assert!(!denies(&careful.rules, "shell:*"));
    // Auch mit Rückfragen bleibt zu, was später ohne Rückfrage liefe.
    assert!(denies(&careful.rules, "edit:.git/*"));

    let read = known.start(Autonomy::ReadOnly, true);
    assert!(denies(&read.rules, "shell:*") && denies(&read.rules, "edit:*"));

    // Kennt die App nicht alle Agenten, bleibt es bei der Sperre.
    let unknown = place("opencode v2.6.7", "kaputt");
    let careful = unknown.start(Autonomy::Careful, true);
    assert!(denies(&careful.rules, "shell:*"));
}

#[test]
fn version_1_fragt_nach_und_verschliesst_ihren_anschluss() {
    let place = place(
        "1.19.6",
        r#"{"agent":{"eigener":{"permission":{"bash":"allow"}}}}"#,
    );
    let careful = place.start(Autonomy::Careful, true);
    assert_eq!(careful.args, ["acp"]);
    let rules = &careful.config["agent"]["eigener"]["permission"];
    assert_eq!(rules["bash**"], "ask");
    assert_eq!(rules["external_directory**"], "ask");
    assert_eq!(rules["edit**"][".git/*"], "deny");
    // Anfragen von Unteragenten gibt sie nicht weiter, der Lauf hinge fest.
    assert_eq!(rules["task**"], "deny");
    assert_eq!(
        careful.config["experimental"]["continue_loop_on_deny"],
        true
    );
    assert!(careful.server_password.len() >= 16);
    assert_ne!(
        careful.server_password,
        place.start(Autonomy::Careful, true).server_password
    );

    let free = place.start(Autonomy::Autonomous, true).config;
    assert_eq!(free["permission"], json!({ "task": "deny" }));
    let read = place.start(Autonomy::ReadOnly, true).config;
    assert_eq!(read["agent"]["eigener"]["permission"]["bash**"], "deny");
}
