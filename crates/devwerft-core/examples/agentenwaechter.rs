//! Prüft einen installierten Agenten gegen das, worauf sich die App verlässt
//! (ADR-0059). Das Modell ist nachgebaut: keine Anmeldung, keine Kosten.
//!
//! ```bash
//! cargo run -p devwerft-core --example agentenwaechter -- codex <leerer ordner>
//! ```
//!
//! Der Agent kommt wie in der App aus dem Suchpfad. Mit `--abgeschottet` läuft
//! die Abschottung der App mit. Am bequemsten ruft `scripts/agent-watch.mjs`
//! das auf: Es lädt die Agenten und hält deine eigene Anmeldung heraus.
//!
//! Die letzte Zeile ist das Ergebnis als JSON.

#[path = "../tests/common/agent_watch/mod.rs"]
mod agent_watch;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use agent_watch::Watch;
use devwerft_core::harness::HarnessKind;
use devwerft_core::sandbox::{self, Sandbox};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (flags, names): (Vec<_>, Vec<_>) = args.iter().partition(|a| a.starts_with("--"));
    let harness = names.first().and_then(|name| {
        HarnessKind::ALL
            .into_iter()
            .find(|k| [k.program(), k.ecc_target()].contains(&name.as_str()))
    });
    let (Some(harness), Some(base)) = (harness, names.get(1)) else {
        eprintln!("Aufruf: agentenwaechter <agent> <leerer ordner> [--abgeschottet]");
        return ExitCode::from(2);
    };
    let confined = flags.iter().any(|f| *f == "--abgeschottet");
    let base = PathBuf::from(base);
    fs::create_dir_all(&base).expect("Ordner lässt sich nicht anlegen");
    let base = base.canonicalize().expect("Ordner fehlt");
    let home = std::env::home_dir().expect("HOME fehlt");
    if confined {
        sandbox::configure(Sandbox {
            home: home.clone(),
            settings: base.join("sandbox.json"),
            cache: base.join("cache"),
        });
        println!(
            "Abschottung: {:?}, verschachtelbar: {}",
            sandbox::detect(),
            sandbox::nests()
        );
    }
    let watch = Watch {
        harness,
        program: harness.program(),
        place: base.join("lauf"),
        home,
        confined,
        limit: Duration::from_secs(120),
    };
    let version = watch.version();
    let faults = match version {
        Some(_) => watch.run(),
        None => vec!["„--version“ gibt keine Auskunft".into()],
    };
    let name = version.as_deref().unwrap_or("unbekannte Version");
    for fault in &faults {
        println!("{} {name}: {fault}", harness.label());
    }
    println!(
        "{}",
        serde_json::json!({
            "agent": harness.program(), "label": harness.label(),
            "version": version, "faults": faults,
        })
    );
    if faults.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
