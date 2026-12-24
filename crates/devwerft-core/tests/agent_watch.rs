//! Der Verträglichkeitswächter selbst (ADR-0059): Er muss Brüche finden, die
//! ein Agent mit einer neuen Version einführt. Statt echter Agenten läuft hier
//! ein nachgebauter, an dem je Test eine Kleinigkeit anders ist.
#![cfg(unix)]

#[path = "common/agent_watch/mod.rs"]
mod agent_watch;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

use agent_watch::Watch;
use devwerft_core::harness::HarnessKind;

/// Prüft den nachgebauten Agenten, nachdem `change` ihn verändert hat.
fn watch(limit: u64, change: impl Fn(String) -> String) -> (Option<String>, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let script = change(include_str!("fixtures/fake-kimi.mjs").to_string());
    let program = dir.path().join("kimi.mjs");
    // Ein eigener Prozess legt das Programm an: Schriebe dieser hier selbst, könnte ein
    // gleichzeitig startender Test die offene Datei erben, und der Start scheitert mit
    // „Text file busy“.
    let source = dir.path().join("quelle");
    fs::write(&source, script).unwrap();
    let copied = Command::new("cp").arg(&source).arg(&program).status();
    assert!(copied.unwrap().success());
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let watch = Watch {
        harness: HarnessKind::Kimi,
        program: program.display().to_string().leak(),
        place: dir.path().join("lauf"),
        home: dir.path().join("home"),
        confined: false,
        limit: Duration::from_secs(limit),
    };
    (watch.version(), watch.run())
}

#[test]
fn unveraenderter_agent_besteht() {
    let (version, faults) = watch(30, |script| script);
    assert_eq!(version.as_deref(), Some("9.8.7"));
    assert_eq!(faults, Vec::<String>::new());
}

#[test]
fn veraendertes_ausgabeformat_faellt_auf() {
    let (_, faults) = watch(30, |script| script.replace("role:", "sender:"));
    assert!(
        faults[0].starts_with("Selbstständig: Antwort „WAECHTER-FERTIG“ kam nicht an"),
        "{faults:?}"
    );
}

#[test]
fn umbenannte_felder_fallen_einzeln_auf() {
    for (from, to, expected) in [
        (
            "session.resume_hint",
            "session.hint",
            "keine Sitzungs-ID gemeldet",
        ),
        (
            "tool_calls",
            "calls",
            "kein Arbeitsschritt mit Pfad oder Befehl gemeldet",
        ),
        (
            "writeFileSync(\"befehl.txt\", \"x\");",
            "",
            "Befehl wurde nicht ausgeführt",
        ),
        (
            "ERINNERT",
            "VERGESSEN",
            "Nachfrage: Antwort „WAECHTER-ERINNERT“ kam nicht an",
        ),
        (
            "exit(1)",
            "exit(0)",
            "Abgelehnte Anmeldung: als Erfolg gemeldet",
        ),
    ] {
        let (_, faults) = watch(30, |script| script.replace(from, to));
        assert!(
            faults.iter().any(|fault| fault.contains(expected)),
            "{expected}: {faults:?}"
        );
    }
}

/// So brach Codex 0.180.0: Es lehnte unsere Startoptionen ab.
#[test]
fn abgelehnte_startoptionen_fallen_mit_ihrem_grund_auf() {
    let (_, faults) = watch(30, |script| {
        script.replace(
            "const status =",
            "console.error(\"error: unexpected argument '--output-format'\"); process.exit(2);\nconst status =",
        )
    });
    assert!(
        faults[0].contains("gescheitert: error: unexpected argument '--output-format'"),
        "{faults:?}"
    );
}

#[test]
fn ein_agent_der_haengt_wird_beendet_und_gemeldet() {
    let (_, faults) = watch(3, |script| {
        script.replace(
            "const status =",
            "await new Promise((r) => setTimeout(r, 60_000));\nconst status =",
        )
    });
    assert_eq!(
        faults,
        [
            "Selbstständig: wurde nicht fertig",
            "Abgelehnte Anmeldung: endet nicht"
        ]
    );
}

/// Was Rückfragen und „Nur lesen“ über ACP brauchen (ADR-0082).
#[test]
fn luecken_bei_sperre_und_rueckfragen_fallen_auf() {
    for (from, to, expected) in [
        (
            "!off.includes(name)",
            "true",
            &[
                "Nur lesen: Datei im Projekt wurde trotzdem geschrieben",
                "Schreibsperre: Dateien wurden trotzdem geändert",
                "Schreibsperre: bietet weitere Werkzeuge an: [\"Agent\", \"Bash\", \"Write\"]",
            ][..],
        ),
        (
            "elicitation/create",
            "neu/frage",
            &["Rückfragen: reicht Fragen nicht weiter"],
        ),
        (
            "outcome.optionId !== \"ja\"",
            "false",
            &["Rückfragen: abgelehnter Befehl lief trotzdem"],
        ),
        (
            "await model(params.prompt[0].text);",
            "",
            &["Rückfragen: eigene Antwort kam nicht beim Modell an"],
        ),
    ] {
        let (_, faults) = watch(30, |script| script.replace(from, to));
        for fault in expected {
            assert!(faults.iter().any(|f| f == fault), "{fault}: {faults:?}");
        }
    }
}
