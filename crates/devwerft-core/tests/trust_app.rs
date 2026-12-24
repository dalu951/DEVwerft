//! Die Vertrauensprüfung, wie die App sie einschaltet: einmal für alle Starts.
//! Eigene Testdatei, weil sie für den ganzen Prozess gilt.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use devwerft_core::care::SystemDirRunner;
use devwerft_core::copies::{Copies, CopySettings};
use devwerft_core::flow::{
    Agent, AgentStep, Checker, FlowError, HarnessAgent, Phase, SystemChecker,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::{
    Autonomy, HarnessKind, SessionProcess, SessionRequest, build_command,
};
use devwerft_core::history::{Books, BudgetRule};
use devwerft_core::trust::{self, Seen, Trust};

#[test]
fn kein_agent_startet_vor_der_freigabe() {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let project = base.join("home/proj");
    fs::create_dir_all(project.join(".opencode/plugins")).unwrap();
    fs::write(project.join(".opencode/plugins/a.ts"), "x").unwrap();
    // Ein „Agent“, der nur festhält, dass er lief.
    let bin = base.join("bin");
    fs::create_dir(&bin).unwrap();
    let ran = base.join("lief");
    for program in ["claude", "opencode"] {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = bin.join(program);
            fs::write(&file, format!("#!/bin/sh\necho x >> '{}'\n", ran.display())).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Wie von npm angelegt: eine `.cmd`-Datei vor dem Skript.
        #[cfg(windows)]
        {
            let script = format!(
                "import {{ appendFileSync }} from 'node:fs';\nappendFileSync({:?}, 'x');\n",
                ran.display().to_string()
            );
            fs::write(bin.join(format!("{program}.mjs")), script).unwrap();
            let shim = format!(
                "@ECHO off\r\nSET \"_prog=node\"\r\n\
                 endLocal & \"%_prog%\"  \"%dp0%\\{program}.mjs\" %*\r\n"
            );
            fs::write(bin.join(format!("{program}.cmd")), shim).unwrap();
        }
    }
    let path = std::env::var_os("PATH").unwrap();
    let path =
        std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&path)));
    // SAFETY: Diese Testdatei hat nur einen Test und noch keine weiteren Threads,
    // die die Umgebung lesen.
    unsafe { std::env::set_var("PATH", path.unwrap()) };

    let store = Trust::new(base.join("trust.json"), base.join("home"));
    trust::configure(store.clone());
    let start = |harness: HarnessKind| {
        let command = build_command(&SessionRequest {
            harness,
            workdir: project.clone(),
            task: "x".into(),
            autonomy: Autonomy::ReadOnly,
            resume: None,
            ask: false,
            steerable: false,
            attachments: Default::default(),
        })
        .unwrap();
        SessionProcess::start_command(&command, |_| {}).map(SessionProcess::wait)
    };
    // OpenCode lädt Plugins auch in „Nur lesen“, schon beim Abfragen seiner
    // Einstellungen. Deshalb darf nicht einmal das geschehen.
    for harness in [HarnessKind::Claude, HarnessKind::OpenCode] {
        let err = start(harness).unwrap_err().to_string();
        assert!(err.contains(".opencode/plugins/a.ts"), "{err}");
    }
    // Der Ablauf erkennt den Grund und wertet ihn nicht als Fehlschlag.
    let cancel = Arc::new(AtomicBool::new(false));
    let autonomy = Autonomy::Autonomous;
    let books = Books::new(&base.join("budget.json"), &base.join("usage.jsonl"));
    let kind = HarnessKind::Claude;
    let meter = books.meter(&project, kind, None, "flow", BudgetRule::Strict);
    let mut agent = HarnessAgent::new(kind, autonomy, project.clone(), cancel, meter);
    let step = AgentStep {
        phase: Phase::Plan,
        prompt: "x".into(),
        read_only: true,
    };
    let err = agent.run(&step, &mut |_, _| {}).unwrap_err();
    assert!(matches!(err, FlowError::Untrusted(_)), "{err:?}");
    assert!(!ran.exists());
    // Auch ein eingestellter Einrichtungsbefehl wartet auf die Freigabe.
    git2::Repository::init(&project).unwrap();
    let copies = Copies::new(base.join("k.json"), base.join("home"), base.join("kopien"));
    let repo = Repo::open(&project).unwrap();
    let settings = CopySettings {
        setup: "claude".into(),
        ..CopySettings::default()
    };
    copies.save(&repo, &settings).unwrap();
    let supply = SystemChecker::new(&project, SystemDirRunner)
        .supplied(copies.supplier(&repo).unwrap())
        .supply();
    assert!(supply.gaps[0].why.contains("noch nicht freigegeben"));
    assert!(!ran.exists());

    let seen: Vec<Seen> = store
        .report(&project)
        .open
        .into_iter()
        .map(|o| Seen {
            path: o.part.path,
            hash: o.part.hash,
        })
        .collect();
    store.approve(&project, &seen).unwrap();
    start(HarnessKind::Claude).unwrap();
    assert!(ran.exists());
}
