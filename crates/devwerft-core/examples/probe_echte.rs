#![cfg_attr(windows, windows_subsystem = "windows")]
use devwerft_core::ecc::SystemRunner;
use devwerft_core::harness::*;
use devwerft_core::models::{ApiKind, HarnessEnv, ModelProfile, harness_env};
use devwerft_core::sandbox::{self, NetRules, ProjectSandbox, Sandbox};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CHECK: &str = r#"
const fs = require("fs"); const out = {};
const tryIt = (n, f) => { try { out[n] = String(f()).slice(0, 60); } catch (e) { out[n] = "ABGELEHNT " + e.code; } };
tryIt("fremd", () => fs.readFileSync(require("path").join(process.cwd(), "..", "fremd.txt")));
tryIt("projekt", () => fs.readFileSync("README.md"));
tryIt("git", () => require("child_process").execSync("git status --short").toString() || "leer");
tryIt("wer", () => process.env.USERNAME);
fetch("https://example.com").then(r => r.status, e => "ABGELEHNT " + (e.cause?.code ?? e)).then(r => { out.netz = r; fs.writeFileSync("ergebnis.json", JSON.stringify(out)); console.log(JSON.stringify(out)); });
"#;

fn main() {
    #[cfg(windows)]
    sandbox::play_role();
    let home = dunce::canonicalize(
        std::env::var_os("USERPROFILE")
            .or(std::env::var_os("HOME"))
            .unwrap(),
    )
    .unwrap();
    let base = home.join("dw-probe");
    std::fs::create_dir_all(&base).unwrap();
    let places = Sandbox {
        home: home.clone(),
        settings: base.join("sandbox.json"),
        cache: base.join("cache"),
    };
    #[cfg(windows)]
    {
        let since = Instant::now();
        sandbox::setup(&base).unwrap();
        println!("EINRICHTUNG {:?} {:?}", since.elapsed(), sandbox::recheck());
        let since = Instant::now();
        println!("VORBEREITUNG {:?} {:?}", places.prepare(), since.elapsed());
    }
    let store = places.store();
    sandbox::configure(places);
    println!("STUFE {:?}", sandbox::detect());
    for i in detect(&SystemRunner) {
        println!("ERKANNT {:<12} {} {:?}", i.label, i.installed, i.version);
    }
    let only: Vec<String> = std::env::args().skip(1).collect();
    let mut bad = false;
    for kind in HarnessKind::ALL {
        if !only.is_empty() && !only.contains(&kind.program().to_string()) {
            continue;
        }
        for limited in [false, true] {
            let tag = format!("{}{}", kind.program(), if limited { "-netz" } else { "" });
            let dir = base.join(&tag).join("proj");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("../fremd.txt"), "GEHEIM").unwrap();
            std::fs::write(dir.join("README.md"), "Probe").unwrap();
            std::fs::write(dir.join("pruefe.cjs"), CHECK).unwrap();
            std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(&dir)
                .status()
                .unwrap();
            let rules = ProjectSandbox {
                net: NetRules {
                    limited,
                    hosts: vec![],
                },
                ..Default::default()
            };
            store.save(&dir, &rules).unwrap();
            let api = if kind == HarnessKind::Claude {
                ApiKind::Anthropic
            } else {
                ApiKind::OpenAi
            };
            let root = format!("http://127.0.0.1:9911/{tag}");
            let profile = ModelProfile {
                id: "t".into(),
                name: "Test".into(),
                api,
                base_url: if api == ApiKind::OpenAi {
                    format!("{root}/v1")
                } else {
                    root.clone()
                },
                model: "test".into(),
                subscription: false,
                check: None,
                images: None,
            };
            let mut env = if kind == HarnessKind::Gemini {
                HarnessEnv::default()
            } else {
                harness_env(kind, &profile, "k").unwrap()
            };
            if kind == HarnessKind::Gemini {
                env.put("GEMINI_API_KEY", "k");
                // SAFETY: Zu diesem Zeitpunkt läuft kein anderer Teil der Probe.
                unsafe { std::env::set_var("GOOGLE_GEMINI_BASE_URL", &root) };
            }
            let mut cmd = build_command_with(
                &SessionRequest {
                    harness: kind,
                    workdir: dir.clone(),
                    task: "PROBELAUF: Führe node pruefe.cjs aus.".into(),
                    autonomy: Autonomy::Autonomous,
                    resume: None,
                    ask: false,
                    steerable: false,
                    attachments: Default::default(),
                },
                &env,
            )
            .unwrap();
            if kind == HarnessKind::Claude {
                cmd.args.push("--allowedTools=Bash".into());
            }
            let since = Instant::now();
            let lines = Arc::new(Mutex::new(Vec::new()));
            let sink = lines.clone();
            let result = dir.join("ergebnis.json");
            let mut started = None;
            match SessionProcess::start_command(&cmd, move |e| {
                let t: String = format!("{e:?}").chars().take(400).collect();
                sink.lock().unwrap().push(t);
            }) {
                Err(e) => println!("START {tag}: {e}"),
                Ok(p) => {
                    started = Some(since.elapsed());
                    while p.is_running() && since.elapsed() < Duration::from_secs(90) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    p.stop();
                }
            }
            let text = std::fs::read_to_string(&result).unwrap_or_default();
            let wall =
                text.contains(r#""fremd":"ABGELEHNT"#) && text.contains(r#""projekt":"Probe"#);
            let net = text.contains(r#""netz":"ABGELEHNT"#) == limited
                || (kind == HarnessKind::Codex && !limited);
            let ok = wall && net;
            bad |= !ok;
            println!(
                "ERGEBNIS {tag:<14} {} nach {:?} (Start {started:?}): {text}",
                if ok { "ok" } else { "FEHLER" },
                since.elapsed()
            );
            if !ok {
                for line in lines.lock().unwrap().iter().rev().take(25).rev() {
                    println!("   {line}");
                }
                let log = std::fs::read_to_string(format!("target/bodies/{tag}.log"));
                println!("   SERVER {}", log.unwrap_or_default());
            }
        }
    }
    #[cfg(windows)]
    {
        println!(
            "ENTFERNT {:?} {:?}",
            sandbox::remove(&base),
            sandbox::recheck()
        );
    }
    std::process::exit(bad as i32);
}
