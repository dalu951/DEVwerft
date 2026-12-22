//! Echte iroh-Endpunkte im selben Prozess, nur direkte Verbindungen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_link::{
    CompanionLink, DesktopLink, DesktopState, LinkError, Network, PairedDevice, ProjectBrief,
    RemoteStartKind, SessionSummary, Ticket, ToCompanion, ToDesktop, new_secret_key,
    validate_relay_url,
};
use tokio::sync::broadcast;

type StartedLog = Arc<Mutex<Vec<(String, RemoteStartKind, String, Option<String>)>>>;

struct FakeState {
    events: broadcast::Sender<(u64, serde_json::Value)>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
    remote_control: Arc<AtomicBool>,
    started: StartedLog,
    stopped: Arc<Mutex<Vec<u64>>>,
}

impl DesktopState for FakeState {
    fn sessions(&self) -> Vec<SessionSummary> {
        vec![SessionSummary {
            id: 7,
            task: "Login-Seite bauen".into(),
            running: true,
            flow: false,
            open: vec![serde_json::json!({"kind": "approval", "request_id": "r1"})],
        }]
    }
    fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)> {
        self.events.subscribe()
    }
    fn answer(&self, session: u64, request: &str, answer: serde_json::Value) -> Result<(), String> {
        let mut answers = self.answers.lock().unwrap();
        if answers.iter().any(|(_, r, _)| r == request) {
            return Err("Schon beantwortet.".into());
        }
        answers.push((session, request.to_string(), answer));
        Ok(())
    }
    fn projects(&self) -> Vec<ProjectBrief> {
        vec![ProjectBrief {
            id: "proj-1".into(),
            name: "DEVwerft".into(),
            branch: Some("main".into()),
            dirty: 2,
            running: 1,
        }]
    }
    fn remote_control_enabled(&self) -> bool {
        self.remote_control.load(Ordering::Relaxed)
    }
    fn start_remote(
        &self,
        project_id: &str,
        kind: RemoteStartKind,
        task: &str,
        harness: Option<&str>,
    ) -> Result<u64, String> {
        if project_id != "proj-1" {
            return Err("Unbekanntes Projekt.".into());
        }
        self.started.lock().unwrap().push((
            project_id.to_string(),
            kind,
            task.to_string(),
            harness.map(String::from),
        ));
        Ok(42)
    }
    fn stop_session(&self, session: u64) -> Result<(), String> {
        self.stopped.lock().unwrap().push(session);
        Ok(())
    }
}

struct Setup {
    desktop: DesktopLink,
    saved: Arc<Mutex<Vec<PairedDevice>>>,
    events: broadcast::Sender<(u64, serde_json::Value)>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
    remote_control: Arc<AtomicBool>,
    started: StartedLog,
    stopped: Arc<Mutex<Vec<u64>>>,
}

async fn desktop(devices: Vec<PairedDevice>) -> Setup {
    let (events, _) = broadcast::channel(16);
    let saved = Arc::new(Mutex::new(devices.clone()));
    let store = Arc::clone(&saved);
    let answers = Arc::new(Mutex::new(Vec::new()));
    let remote_control = Arc::new(AtomicBool::new(false));
    let started = Arc::new(Mutex::new(Vec::new()));
    let stopped = Arc::new(Mutex::new(Vec::new()));
    let desktop = DesktopLink::start(
        new_secret_key(),
        "Werkstatt-PC".into(),
        devices,
        move |d| *store.lock().unwrap() = d.to_vec(),
        Arc::new(FakeState {
            events: events.clone(),
            answers: Arc::clone(&answers),
            remote_control: Arc::clone(&remote_control),
            started: Arc::clone(&started),
            stopped: Arc::clone(&stopped),
        }),
        Network::LocalOnly,
    )
    .await
    .unwrap();
    Setup {
        desktop,
        saved,
        events,
        answers,
        remote_control,
        started,
        stopped,
    }
}

async fn connect(
    ticket: &Ticket,
    key: devwerft_link::SecretKey,
    code: Option<String>,
) -> Result<CompanionLink, LinkError> {
    CompanionLink::connect(
        key,
        ticket.addr.clone(),
        "Pixel 9",
        code,
        Network::LocalOnly,
    )
    .await
}

#[tokio::test]
async fn koppeln_mit_code_danach_ohne_code() {
    let s = desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    let decoded = Ticket::decode(&ticket.encode()).unwrap();
    assert_eq!(decoded, ticket);

    let phone = new_secret_key();
    let mut link = connect(&decoded, phone.clone(), Some(decoded.code.clone()))
        .await
        .unwrap();
    assert_eq!(link.desktop(), "Werkstatt-PC");
    let saved = s.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Pixel 9");
    assert_eq!(saved[0].id, phone.public().to_string());
    assert!(!s.desktop.pairing_active(), "Code ist nur einmal gültig");

    link.send(ToDesktop::Status).await.unwrap();
    let ToCompanion::Status(status) = link.recv().await.unwrap() else {
        panic!("Status erwartet")
    };
    assert_eq!(status.sessions[0].task, "Login-Seite bauen");
    link.close().await;

    // Später: gleiches Gerät, kein Code nötig.
    let link = connect(&ticket, phone, None).await.unwrap();
    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn fremdes_geraet_ohne_oder_mit_falschem_code_wird_abgelehnt() {
    let s = desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;

    let err = connect(&ticket, new_secret_key(), None)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, LinkError::Rejected(r) if r.contains("nicht gekoppelt")));

    let err = connect(&ticket, new_secret_key(), Some("FALSCH".into()))
        .await
        .err()
        .unwrap();
    assert!(matches!(err, LinkError::Rejected(r) if r.contains("stimmt nicht")));
    assert!(s.saved.lock().unwrap().is_empty());
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn abgelaufener_code_gilt_nicht() {
    let s = desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_millis(1)).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let err = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .err()
        .unwrap();
    assert!(matches!(err, LinkError::Rejected(r) if r.contains("abgelaufen")));
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn zu_viele_falsche_codes_beenden_die_kopplung() {
    let s = desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    for _ in 0..5 {
        let _ = connect(&ticket, new_secret_key(), Some("XXXX".into())).await;
    }
    assert!(!s.desktop.pairing_active());
    let err = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .err()
        .unwrap();
    assert!(matches!(err, LinkError::Rejected(r) if r.contains("keine Kopplung")));
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn ereignisse_kommen_live_an_und_entfernen_trennt() {
    let phone = new_secret_key();
    let known = PairedDevice {
        id: phone.public().to_string(),
        name: "Pixel 9".into(),
        paired_at: 0,
    };
    let s = desktop(vec![known]).await;
    let ticket = Ticket {
        addr: s.desktop.addr(),
        code: String::new(),
        desktop: String::new(),
    };
    let mut link = connect(&ticket, phone.clone(), None).await.unwrap();
    link.send(ToDesktop::Subscribe).await.unwrap();
    // Status als Rundreise: danach ist das Abo sicher aktiv.
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));

    s.events
        .send((7, serde_json::json!({"kind": "text", "text": "Plane …"})))
        .unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), link.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        msg,
        ToCompanion::Event {
            session: 7,
            event: serde_json::json!({"kind": "text", "text": "Plane …"})
        }
    );

    s.desktop.revoke(&phone.public().to_string());
    assert!(s.saved.lock().unwrap().is_empty());
    let after = tokio::time::timeout(Duration::from_secs(5), link.recv())
        .await
        .unwrap();
    assert!(after.is_err(), "Verbindung muss getrennt sein");
    let err = connect(&ticket, phone, None).await.err().unwrap();
    assert!(matches!(err, LinkError::Rejected(_)));
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn handy_beantwortet_freigaben() {
    let phone = new_secret_key();
    let known = PairedDevice {
        id: phone.public().to_string(),
        name: "Pixel 9".into(),
        paired_at: 0,
    };
    let s = desktop(vec![known]).await;
    let ticket = Ticket {
        addr: s.desktop.addr(),
        code: String::new(),
        desktop: String::new(),
    };
    let mut link = connect(&ticket, phone, None).await.unwrap();
    link.send(ToDesktop::Status).await.unwrap();
    let ToCompanion::Status(status) = link.recv().await.unwrap() else {
        panic!("Status erwartet")
    };
    // Offene Anfragen stehen im Status, auch ohne Abo.
    assert_eq!(status.sessions[0].open[0]["request_id"], "r1");

    let answer = ToDesktop::Answer {
        session: 7,
        request: "r1".into(),
        answer: serde_json::json!({"kind": "allow"}),
    };
    link.send(answer.clone()).await.unwrap();
    // Zweite Antwort: Fehler zurück, Verbindung bleibt.
    link.send(answer).await.unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), link.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        msg,
        ToCompanion::Error {
            message: "Schon beantwortet.".into()
        }
    );
    let answers = s.answers.lock().unwrap().clone();
    assert_eq!(
        answers,
        [(7, "r1".to_string(), serde_json::json!({"kind": "allow"}))]
    );
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));
    link.close().await;
    s.desktop.shutdown().await;
}

#[test]
fn kaputte_tickets_werden_abgelehnt() {
    for bad in [
        "",
        "DEVWERFT1:",
        "DEVWERFT1:!!!",
        "https://example.org",
        "DEVWERFT1:e30",
    ] {
        assert_eq!(Ticket::decode(bad), Err(LinkError::InvalidTicket), "{bad}");
    }
}

#[tokio::test]
async fn projekte_und_fernsteuerung_opt_in() {
    let phone = new_secret_key();
    let known = PairedDevice {
        id: phone.public().to_string(),
        name: "Pixel 9".into(),
        paired_at: 0,
    };
    let s = desktop(vec![known]).await;
    let ticket = Ticket {
        addr: s.desktop.addr(),
        code: String::new(),
        desktop: String::new(),
    };
    let mut link = connect(&ticket, phone, None).await.unwrap();

    // Standard: Fernsteuerung ist deaktiviert, Projekt-Übersicht geht trotzdem.
    link.send(ToDesktop::Projects).await.unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), link.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        msg,
        ToCompanion::Projects {
            projects: vec![ProjectBrief {
                id: "proj-1".into(),
                name: "DEVwerft".into(),
                branch: Some("main".into()),
                dirty: 2,
                running: 1,
            }],
            remote_control: false,
        }
    );

    // Start und Stop werden abgewiesen, solange remote_control == false.
    link.send(ToDesktop::Start {
        project_id: "proj-1".into(),
        kind: RemoteStartKind::Session,
        task: "Tests ergänzen".into(),
        harness: Some("claude".into()),
    })
    .await
    .unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet")
    };
    assert!(!ok);
    assert_eq!(session, None);

    link.send(ToDesktop::Stop { session: 7 }).await.unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet")
    };
    assert!(!ok);
    assert_eq!(session, Some(7));
    assert!(s.started.lock().unwrap().is_empty());
    assert!(s.stopped.lock().unwrap().is_empty());

    // Nach Opt-in klappen Start, unbekanntes Projekt (Fehler) und Stop.
    s.remote_control.store(true, Ordering::Relaxed);
    link.send(ToDesktop::Projects).await.unwrap();
    let ToCompanion::Projects { remote_control, .. } = link.recv().await.unwrap() else {
        panic!("Projects erwartet")
    };
    assert!(remote_control);

    link.send(ToDesktop::Start {
        project_id: "proj-1".into(),
        kind: RemoteStartKind::Flow,
        task: "Feature bauen".into(),
        harness: None,
    })
    .await
    .unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet")
    };
    assert!(ok);
    assert_eq!(session, Some(42));
    assert_eq!(
        s.started.lock().unwrap().as_slice(),
        &[(
            "proj-1".into(),
            RemoteStartKind::Flow,
            "Feature bauen".into(),
            None
        )]
    );

    link.send(ToDesktop::Start {
        project_id: "../etc".into(),
        kind: RemoteStartKind::Session,
        task: "Lesen".into(),
        harness: None,
    })
    .await
    .unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet")
    };
    assert!(!ok);
    assert_eq!(session, None);

    link.send(ToDesktop::Stop { session: 42 }).await.unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet")
    };
    assert!(ok);
    assert_eq!(session, Some(42));
    assert_eq!(s.stopped.lock().unwrap().as_slice(), &[42]);

    link.close().await;
    s.desktop.shutdown().await;
}

#[test]
fn relay_url_pruefung() {
    for ok in [
        "https://relay.example.org",
        "https://relay.example.org:8443/path",
        "http://localhost:3340",
        "http://127.0.0.1:3340",
        "http://[::1]:3340",
    ] {
        assert!(validate_relay_url(ok).is_ok(), "sollte gelten: {ok}");
    }
    for bad in [
        "",
        "   ",
        "http://relay.example.org",
        "http://localhost.evil.com",
        "ftp://relay.example.org",
        "https://user:pass@relay.example.org",
        "nicht-eine-url",
    ] {
        assert!(validate_relay_url(bad).is_err(), "sollte ablehnen: {bad}");
    }
}

#[tokio::test]
async fn rate_limit_bremst_wiederholte_fehlversuche() {
    let s = desktop(vec![]).await;
    let ticket = Ticket {
        addr: s.desktop.addr(),
        code: String::new(),
        desktop: String::new(),
    };
    let mut throttled = false;
    for _ in 0..22 {
        let err = connect(&ticket, new_secret_key(), None)
            .await
            .err()
            .unwrap();
        if matches!(err, LinkError::Rejected(r) if r.contains("Zu viele")) {
            throttled = true;
            break;
        }
    }
    assert!(throttled, "Rate-Limit muss nach 20 Fehlversuchen greifen");
    s.desktop.shutdown().await;
}
