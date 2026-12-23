use devwerft_core::ecc::SystemRunner;
use devwerft_core::harness::*;
use devwerft_core::models::{ApiKind, HarnessEnv, ModelProfile, harness_env};
use std::time::{Duration, Instant};
const TASK: &str = "Zeile eins: Größe ändern – 日本 🚀\n\" & echo x> pwned.txt & \"\n& echo x> pwned.txt\na | more > pwned.txt && echo x> pwned.txt || echo ^& ^\" %PATH% %~dp0 !PATH!\n$(echo x> pwned.txt) `echo x> pwned.txt` ; echo x> pwned.txt\n\n\tEnde mit \\\"Pfad\\\" C:\\neuer ordner\\";
fn main() {
    let only: Vec<String> = std::env::args().skip(1).collect();
    let mut bad = false;
    for i in detect(&SystemRunner) {
        println!("ERKANNT {:<12} {} {:?}", i.label, i.installed, i.version);
    }
    let bodies = std::path::absolute("target/bodies").unwrap();
    for (kind, ask) in HarnessKind::ALL
        .iter()
        .map(|k| (*k, false))
        .chain([(HarnessKind::Claude, true)])
    {
        if !only.is_empty() && !only.contains(&kind.program().to_string()) {
            continue;
        }
        let tag = format!("{}{}", kind.program(), if ask { "-live" } else { "" });
        let dir = std::path::absolute(format!("target/probe/{tag}")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap();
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
            subscription: true,
            check: None,
        };
        let mut env = if kind == HarnessKind::Gemini {
            HarnessEnv::default()
        } else {
            harness_env(kind, &profile, "k").unwrap()
        };
        env.put("NO_PROXY", "127.0.0.1");
        env.put("no_proxy", "127.0.0.1");
        env.put("GEMINI_API_KEY", "k");
        env.put("GOOGLE_GEMINI_BASE_URL", &root);
        let autonomy = if kind == HarnessKind::Kimi {
            Autonomy::Autonomous
        } else {
            Autonomy::ReadOnly
        };
        let cmd = build_command_with(
            &SessionRequest {
                harness: kind,
                workdir: dir.clone(),
                task: TASK.into(),
                autonomy,
                resume: None,
                ask,
            },
            &env,
        )
        .unwrap();
        let since = Instant::now();
        let log = tag.clone();
        let hit = |t: &str| {
            std::fs::read_to_string(bodies.join(&tag))
                .is_ok_and(|b| b.replace('\r', "").contains(t))
        };
        match SessionProcess::start_command(&cmd, move |e| {
            let t: String = format!("{e:?}").chars().take(300).collect();
            println!("   {log}: {t}")
        }) {
            Err(e) => println!("START {tag}: {e}"),
            Ok(p) => {
                while p.is_running() && since.elapsed() < Duration::from_secs(60) && !hit(TASK) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                p.stop();
            }
        }
        let ok = hit(TASK) && hit(WORKFLOW_PROMPT) && !dir.join("pwned.txt").exists();
        bad |= !ok;
        println!(
            "ERGEBNIS {tag:<12} Auftrag {} Arbeitsweise {} pwned {} ({:?})",
            hit(TASK),
            hit(WORKFLOW_PROMPT),
            dir.join("pwned.txt").exists(),
            since.elapsed()
        );
    }
    std::process::exit(bad as i32);
}
