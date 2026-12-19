//! Echte iroh-Endpunkte im selben Prozess, nur direkte Verbindungen.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_link::{
    CompanionLink, DesktopLink, DesktopState, LinkError, Network, PairedDevice, SessionSummary,
    Ticket, ToCompanion, ToDesktop, new_secret_key,
};
use tokio::sync::broadcast;

struct FakeState {
    events: broadcast::Sender<(u64, serde_json::Value)>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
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
}

struct Setup {
    desktop: DesktopLink,
    saved: Arc<Mutex<Vec<PairedDevice>>>,
    events: broadcast::Sender<(u64, serde_json::Value)>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
}

async fn desktop(devices: Vec<PairedDevice>) -> Setup {
    let (events, _) = broadcast::channel(16);
    let saved = Arc::new(Mutex::new(devices.clone()));
    let store = Arc::clone(&saved);
    let answers = Arc::new(Mutex::new(Vec::new()));
    let desktop = DesktopLink::start(
        new_secret_key(),
        "Werkstatt-PC".into(),
        devices,
        move |d| *store.lock().unwrap() = d.to_vec(),
        Arc::new(FakeState {
            events: events.clone(),
            answers: Arc::clone(&answers),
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
