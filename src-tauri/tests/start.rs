//! Startet die gebaute App wirklich (ADR-0056). Braucht eine Anzeige und die
//! eingebettete Oberfläche, deshalb nur auf Wunsch:
//!
//! ```bash
//! npm run build
//! cargo test -p devwerft --features tauri/custom-protocol --test start -- --ignored
//! ```

use std::fs::{self, File};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(120);

#[test]
#[ignore = "braucht eine Anzeige und npm run build"]
fn die_app_startet_und_ihre_oberflaeche_meldet_sich() {
    assert!(
        !tauri::is_dev(),
        "mit --features tauri/custom-protocol starten"
    );
    // Eigener Heimordner, damit kein echtes Projekt des Rechners geladen wird.
    let home = tempfile::tempdir().unwrap();
    let log = home.path().join("ausgabe.txt");
    let out = File::create(&log).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_devwerft"));
    command
        .env("DEVWERFT_START_CHECK", "1")
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out);
    if cfg!(unix) {
        command.env("HOME", home.path());
        for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
            command.env_remove(name);
        }
    }
    let mut app = command.spawn().unwrap();
    let since = Instant::now();
    let status = loop {
        if let Some(status) = app.try_wait().unwrap() {
            break Some(status);
        }
        if since.elapsed() > LIMIT {
            app.kill().unwrap();
            app.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let output = String::from_utf8_lossy(&fs::read(&log).unwrap()).into_owned();
    let status = status.unwrap_or_else(|| panic!("nach {LIMIT:?} nicht bereit:\n{output}"));
    assert!(status.success(), "{status}:\n{output}");
    assert!(output.contains("DEVwerft ist bereit"), "{output}");
}
