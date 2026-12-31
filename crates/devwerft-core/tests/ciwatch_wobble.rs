//! Zufällige Fehler von echten trennen (ADR-0123): einmal neu starten,
//! wackelige Tests merken, Reparatur ab dem dritten Mal vorschlagen.

use devwerft_core::ciwatch::{
    FailedCheck, Next, SUGGEST_AFTER, Shaky, Wobbles, brief_again, safe_to_restart, steady,
};
use devwerft_core::forge::{CiCheck, CiState, RerunScope};

const P: &str = "/p";
const LOG: &str = "test uhr::tickt ... FAILED\nassertion failed";

fn check(name: &str, state: CiState, id: u32) -> CiCheck {
    CiCheck {
        name: name.into(),
        state,
        url: None,
        log: Some(format!("job:{id}")),
        skipped: false,
    }
}

fn failures(checks: &[CiCheck]) -> Vec<FailedCheck> {
    checks
        .iter()
        .filter(|c| c.state == CiState::Failure)
        .map(|c| FailedCheck {
            name: c.name.clone(),
            excerpt: Some(LOG.into()),
            ..Default::default()
        })
        .collect()
}

fn step(known: &mut Wobbles, sha: &str, checks: &[CiCheck], now: i64) -> Next {
    known.next(P, sha, checks, &failures(checks), true, now)
}

use CiState::{Failure as Red, Pending as Runs, Success as Green};

/// Rot, Neustart, grün.
fn wobble(known: &mut Wobbles, sha: &str, now: i64) {
    assert_eq!(
        step(known, sha, &[check("Tests", Red, 1)], now),
        Next::Restart
    );
    known.running(P, sha);
    known.green(P, sha, now + 60);
}

#[test]
fn rot_dann_gruen_startet_keinen_agenten() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ci-wackelig.json");
    let mut known = Wobbles::load(&file);
    wobble(&mut known, "a", 0);
    // Grün bleibt grün, gezählt wird einmal. Das Gedächtnis überlebt einen Neustart.
    known.green(P, "a", 90);
    let shaky = Wobbles::load(&file).shaky(P);
    assert_eq!(shaky.len(), 1);
    assert_eq!((shaky[0].name.as_str(), shaky[0].times), ("uhr::tickt", 1));
    assert_eq!(shaky[0].check, "Tests");
    assert!(!shaky[0].suggested());
}

#[test]
fn zweimal_rot_wird_repariert_und_nur_einmal_neu_gestartet() {
    let mut known = Wobbles::default();
    let first = [check("Tests", Red, 1)];
    assert_eq!(step(&mut known, "a", &first, 0), Next::Restart);
    // Der Dienst zeigt noch das alte Ergebnis.
    assert!(matches!(step(&mut known, "a", &first, 30), Next::Wait(_)));
    let running = [check("Tests", Runs, 2), check("Lint", Red, 3)];
    assert!(matches!(step(&mut known, "a", &running, 60), Next::Wait(_)));
    let second = [check("Tests", Red, 2)];
    assert_eq!(step(&mut known, "a", &second, 90), Next::Repair);
    assert!(known.failed_twice(P, "a"));
    assert_eq!(step(&mut known, "a", &second, 120), Next::Repair);
    assert!(known.shaky(P).is_empty());
    // Auch später gibt es für diesen Stand keinen zweiten Neustart.
    known.green(P, "a", 200);
    assert_ne!(step(&mut known, "a", &first, 300), Next::Restart);
    // Ein neuer Stand beginnt von vorn.
    assert_eq!(step(&mut known, "b", &first, 300), Next::Restart);
}

#[test]
fn schnelles_zweites_ergebnis_und_stummer_dienst() {
    // Der Lauf war zwischen zwei Blicken fertig, nur die Kennung ist neu.
    let mut known = Wobbles::default();
    step(&mut known, "a", &[check("Tests", Red, 1)], 0);
    known.restarted(P, "a", 0);
    let again = [check("Tests", Red, 2)];
    assert_eq!(step(&mut known, "a", &again, 30), Next::Repair);
    // Ändert sich gar nichts, wartet der Wächter nicht ewig.
    let mut known = Wobbles::default();
    let same = [check("Tests", Red, 1)];
    step(&mut known, "a", &same, 0);
    known.restarted(P, "a", 0);
    assert!(matches!(step(&mut known, "a", &same, 299), Next::Wait(_)));
    assert_eq!(step(&mut known, "a", &same, 300), Next::Repair);
    assert!(!known.failed_twice(P, "a"));
    // Lehnt der Dienst ab, geht es sofort weiter.
    let mut known = Wobbles::default();
    step(&mut known, "a", &same, 0);
    known.restarted(P, "a", 0);
    known.refused(P, "a");
    assert_eq!(step(&mut known, "a", &same, 1), Next::Repair);
}

#[test]
fn wartet_auf_laufende_pruefungen_aber_nicht_ewig() {
    let mut known = Wobbles::default();
    let checks = [check("Tests", Red, 1), check("Windows", Runs, 2)];
    assert!(matches!(step(&mut known, "a", &checks, 0), Next::Wait(_)));
    assert_eq!(step(&mut known, "a", &checks, 1800), Next::Restart);
    // Wo nicht neu gestartet wird, beginnt die Reparatur wie bisher sofort.
    assert_eq!(
        known.next(P, "b", &checks, &failures(&checks), false, 0),
        Next::Repair
    );
}

#[test]
fn nur_ein_teil_wird_gruen() {
    let mut known = Wobbles::default();
    step(
        &mut known,
        "a",
        &[check("Tests", Red, 1), check("Lint", Red, 2)],
        0,
    );
    known.restarted(P, "a", 0);
    let after = [check("Tests", Green, 3), check("Lint", Red, 4)];
    assert_eq!(step(&mut known, "a", &after, 60), Next::Repair);
    assert_eq!(known.shaky(P)[0].check, "Tests");
    // Wird es später ganz grün, zählt „Tests“ nicht noch einmal mit.
    assert_eq!(step(&mut known, "a", &after, 90), Next::Repair);
    assert_eq!(known.shaky(P)[0].times, 1);
}

#[test]
fn ab_dem_dritten_mal_wird_eine_reparatur_vorgeschlagen() {
    let mut known = Wobbles::default();
    for (i, sha) in ["a", "b", "c"].iter().enumerate() {
        assert!(!known.shaky(P).iter().any(Shaky::suggested));
        wobble(&mut known, sha, i as i64 * 1000);
    }
    let shaky = known.shaky(P);
    assert_eq!(shaky[0].times, SUGGEST_AFTER);
    assert!(shaky[0].suggested());
    assert!(known.shaky("/anderes").is_empty());

    let order = steady(&shaky[0]);
    assert_eq!(order.title, "fix(test): uhr::tickt zuverlässig machen");
    assert!(order.prompt.contains("Check: uhr::tickt"));
    assert!(order.prompt.contains("assertion failed"));
    assert!(order.prompt.contains("Do not skip, disable, weaken"));

    known.forget(P, "uhr::tickt");
    assert!(known.shaky(P).is_empty());
}

#[test]
fn derselbe_test_in_zwei_pruefungen_zaehlt_einmal() {
    let mut known = Wobbles::default();
    let checks = [check("Linux", Red, 1), check("Windows", Red, 2)];
    known.red(P, "a", &checks, &failures(&checks), 0);
    known.green(P, "a", 60);
    let shaky = known.shaky(P);
    assert_eq!((shaky.len(), shaky[0].times), (1, 1));
}

#[test]
fn ohne_erkennbaren_test_zaehlt_die_pruefung() {
    let mut known = Wobbles::default();
    let checks = [check("Tests", Red, 1)];
    let mut many = failures(&checks);
    many[0].excerpt = Some((0..9).map(|i| format!("not ok {i} - t{i}\n")).collect());
    known.red(P, "a", &checks, &many, 0);
    known.green(P, "a", 1);
    many[0].excerpt = None;
    known.red(P, "b", &checks, &many, 2);
    known.green(P, "b", 3);
    let shaky = known.shaky(P);
    assert_eq!((shaky[0].name.as_str(), shaky[0].times), ("Tests", 2));
    assert!(shaky[0].excerpt.as_deref().unwrap().contains("not ok"));
}

#[test]
fn neustart_liefert_nichts_aus() {
    let red = |name| check(name, Red, 1);
    let tests = [red("Tests"), check("Deploy", Green, 2)];
    let safe = |scope, checks: &[CiCheck], main, old| safe_to_restart(scope, checks, main, old);
    assert!(safe(Some(RerunScope::Failed), &tests, true, false));
    assert!(!safe(Some(RerunScope::Whole), &tests, true, false));
    assert!(!safe(
        Some(RerunScope::Failed),
        &[red("release / npm")],
        false,
        false
    ));
    assert!(safe(
        Some(RerunScope::Unseen),
        &[red("Pipeline")],
        false,
        false
    ));
    assert!(!safe(
        Some(RerunScope::Unseen),
        &[red("Pipeline")],
        true,
        false
    ));
    // Überholter Stand, oder der Dienst kann es nicht.
    assert!(!safe(Some(RerunScope::Failed), &tests, false, true));
    assert!(!safe(None, &tests, false, false));
}

#[test]
fn der_agent_erfaehrt_vom_zweiten_mal() {
    let text = brief_again(&failures(&[check("Tests", Red, 1)]));
    assert!(text.contains("failed again"));
    assert!(text.contains("uhr::tickt"));
}
