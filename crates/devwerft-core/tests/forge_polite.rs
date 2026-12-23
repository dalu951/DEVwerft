//! Ratenlimits, Wartezeiten und Zwischenspeicher der Git-Dienste, mit eigener Uhr.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use chrono::{Local, TimeZone};
use devwerft_core::forge::{
    Account, ForgeError, ForgeKind, ForgeMemory, HttpClient, HttpRequest, HttpResponse,
    PoliteClient, client_for,
};

const NOW: i64 = 1_800_000_000;
const USER: &str = r#"{"login":"daniel"}"#;

#[derive(Default)]
struct Script {
    answers: RefCell<VecDeque<HttpResponse>>,
    seen: RefCell<Vec<HttpRequest>>,
}

impl HttpClient for &Script {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        self.seen.borrow_mut().push(request);
        Ok(self
            .answers
            .borrow_mut()
            .pop_front()
            .expect("unerwartete Anfrage"))
    }
}

struct Setup {
    script: Script,
    memory: Arc<ForgeMemory>,
    clock: Arc<AtomicI64>,
}

impl Setup {
    fn new(answers: Vec<HttpResponse>) -> Self {
        Self {
            script: Script {
                answers: RefCell::new(answers.into()),
                seen: RefCell::default(),
            },
            memory: Arc::default(),
            clock: Arc::new(AtomicI64::new(NOW)),
        }
    }

    /// Fragt den angemeldeten Nutzer ab, jedes Mal mit neuem Client wie in der App.
    fn ask(&self, token: &str) -> Result<String, ForgeError> {
        let (now, nap) = (Arc::clone(&self.clock), Arc::clone(&self.clock));
        let http = PoliteClient::new(&self.script, Arc::clone(&self.memory)).with_clock(
            move || now.load(Ordering::SeqCst),
            move |d| {
                nap.fetch_add(d.as_secs() as i64, Ordering::SeqCst);
            },
        );
        let account = Account::new(ForgeKind::GitHub, None, "k");
        let user = client_for(&account, token, &http)?.current_user()?;
        Ok(user.login)
    }

    fn requests(&self) -> usize {
        self.script.seen.borrow().len()
    }

    fn elapsed(&self) -> i64 {
        self.clock.load(Ordering::SeqCst) - NOW
    }
}

fn limit(status: u16, headers: &[(&str, &str)]) -> HttpResponse {
    headers.iter().fold(
        HttpResponse::new(status, r#"{"message":"slow down"}"#),
        |r, (k, v)| r.with_header(k, v),
    )
}

fn until(result: Result<String, ForgeError>) -> Option<i64> {
    match result {
        Err(ForgeError::RateLimited { until }) => until,
        other => panic!("kein Ratenlimit: {other:?}"),
    }
}

#[test]
fn github_meldet_sein_limit_mit_403() {
    let reset = (NOW + 1_200).to_string();
    let setup = Setup::new(vec![limit(
        403,
        &[
            ("X-RateLimit-Remaining", "0"),
            ("X-RateLimit-Reset", &reset),
        ],
    )]);
    let err = setup.ask("t").unwrap_err();
    let time = Local.timestamp_opt(NOW + 1_200, 0).unwrap();
    assert!(
        err.to_string()
            .contains(&time.format("%H:%M Uhr").to_string()),
        "{err}"
    );
}

#[test]
fn waehrend_der_sperre_geht_keine_anfrage_hinaus() {
    let setup = Setup::new(vec![
        limit(429, &[("Retry-After", "600")]),
        HttpResponse::new(200, USER),
        HttpResponse::new(200, USER),
    ]);
    assert_eq!(until(setup.ask("t")), Some(NOW + 600));
    assert_eq!(until(setup.ask("t")), Some(NOW + 600));
    assert_eq!(setup.requests(), 1);
    // Ein anderes Konto ist nicht betroffen.
    assert_eq!(setup.ask("anderes").unwrap(), "daniel");
    setup.clock.store(NOW + 601, Ordering::SeqCst);
    assert_eq!(setup.ask("t").unwrap(), "daniel");
}

#[test]
fn kurze_wartezeiten_ueberbrueckt_die_app_selbst() {
    let setup = Setup::new(vec![
        limit(429, &[("Retry-After", "2")]),
        HttpResponse::new(200, USER),
    ]);
    assert_eq!(setup.ask("t").unwrap(), "daniel");
    assert_eq!(setup.elapsed(), 2);
}

#[test]
fn wiederholt_abgewiesen_gibt_die_app_auf() {
    let short = || limit(429, &[("Retry-After", "1")]);
    let setup = Setup::new(vec![short(), short(), short()]);
    assert!(until(setup.ask("t")).is_some());
    assert_eq!(setup.requests(), 3);
}

#[test]
fn gebremst_ist_nicht_gesperrt() {
    let setup = Setup::new(vec![
        HttpResponse::new(200, USER).with_header("Retry-After", "30"),
        HttpResponse::new(200, USER),
    ]);
    assert_eq!(setup.ask("t").unwrap(), "daniel");
    assert_eq!(setup.elapsed(), 0);
    assert_eq!(setup.ask("t").unwrap(), "daniel");
    assert_eq!(setup.elapsed(), 5);
}

#[test]
fn falsche_uhr_verschiebt_die_wartezeit_nicht() {
    // Der Dienst ist der Uhr hier eine Stunde voraus.
    let server = NOW + 3_600;
    let date = chrono::DateTime::from_timestamp(server, 0)
        .unwrap()
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();
    let setup = Setup::new(vec![limit(
        429,
        &[
            ("RateLimit-Reset", &(server + 300).to_string()),
            ("Date", &date),
        ],
    )]);
    assert_eq!(until(setup.ask("t")), Some(NOW + 300));
}

#[test]
fn zweites_limit_von_github_ohne_zeitangabe_wartet_eine_minute() {
    let setup = Setup::new(vec![HttpResponse::new(
        403,
        r#"{"message":"You have exceeded a secondary rate limit."}"#,
    )]);
    assert_eq!(until(setup.ask("t")), Some(NOW + 60));
}

#[test]
fn fehlende_berechtigung_bleibt_eine_fehlende_berechtigung() {
    let setup = Setup::new(vec![limit(403, &[("X-RateLimit-Remaining", "4999")])]);
    let err = setup.ask("t").unwrap_err();
    assert!(
        matches!(err, ForgeError::Api { status: 403, .. }),
        "{err:?}"
    );
}

#[test]
fn ohne_zeitangabe_sagt_die_meldung_das() {
    let setup = Setup::new(vec![limit(429, &[])]);
    let err = setup.ask("t").unwrap_err();
    assert!(err.to_string().contains("keine Uhrzeit"), "{err}");
}

#[test]
fn unveraenderte_antworten_kommen_aus_dem_zwischenspeicher() {
    let setup = Setup::new(vec![
        HttpResponse::new(200, USER).with_header("ETag", "W/\"a1\""),
        HttpResponse::new(304, ""),
        HttpResponse::new(200, r#"{"login":"neu"}"#).with_header("ETag", "\"a2\""),
        HttpResponse::new(200, USER),
    ]);
    assert_eq!(setup.ask("t").unwrap(), "daniel");
    assert_eq!(setup.ask("t").unwrap(), "daniel");
    assert_eq!(setup.ask("t").unwrap(), "neu");
    // Ein anderes Token bekommt nie die Antwort des ersten.
    setup.ask("anderes").unwrap();
    let sent: Vec<Option<String>> = setup
        .script
        .seen
        .borrow()
        .iter()
        .map(|r| {
            r.headers
                .iter()
                .find(|(k, _)| k == "If-None-Match")
                .map(|(_, v)| v.clone())
        })
        .collect();
    let first = Some("W/\"a1\"".to_string());
    assert_eq!(sent, [None, first.clone(), first, None]);
}

#[test]
fn was_nicht_gespeichert_werden_soll_bleibt_draussen() {
    let answer = || {
        HttpResponse::new(200, USER)
            .with_header("ETag", "\"a\"")
            .with_header("Cache-Control", "no-store")
    };
    let setup = Setup::new(vec![answer(), answer()]);
    setup.ask("t").unwrap();
    setup.ask("t").unwrap();
    assert!(
        setup.script.seen.borrow()[1]
            .headers
            .iter()
            .all(|(k, _)| k != "If-None-Match")
    );
}
