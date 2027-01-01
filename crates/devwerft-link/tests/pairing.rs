//! Echte iroh-Endpunkte im selben Prozess, nur direkte Verbindungen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_link::{
    Ability, Ask, CompanionLink, DesktopLink, DesktopState, LinkError, Network, News, PairedDevice,
    PausedWork, ProjectBrief, RemoteStartKind, SessionSummary, Ticket, ToCompanion, ToDesktop,
    new_secret_key, validate_relay_url,
};
use tokio::sync::{broadcast, watch};

type StartedLog = Arc<Mutex<Vec<(String, RemoteStartKind, String, Option<String>)>>>;

struct FakeState {
    events: broadcast::Sender<(u64, serde_json::Value)>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
    remote_control: Arc<AtomicBool>,
    started: StartedLog,
    stopped: Arc<Mutex<Vec<u64>>>,
    news: Arc<watch::Sender<News>>,
}

impl DesktopState for FakeState {
    fn sessions(&self) -> Vec<SessionSummary> {
        vec![SessionSummary {
            id: 7,
            task: "Login-Seite bauen".into(),
            running: true,
            flow: false,
            conversation: Some("a-1".into()),
            open: vec![serde_json::json!({"kind": "approval", "request_id": "r1"})],
            progress: vec![],
        }]
    }
    fn paused(&self) -> Vec<PausedWork> {
        vec![PausedWork {
            id: "a-1".into(),
            session: Some(7),
            task: "Login-Seite bauen".into(),
            project: "DEVwerft".into(),
            agent: "Claude Code".into(),
            until: Some(1_000),
            at: Some(1_060),
        }]
    }
    fn news(&self) -> watch::Receiver<News> {
        self.news.subscribe()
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
            product: true,
            product_waits: false,
            product_resumes: None,
            ..ProjectBrief::default()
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
    fn allows(&self, ability: Ability) -> Option<bool> {
        match ability {
            Ability::History => Some(true),
            Ability::FollowUp => Some(self.remote_control.load(Ordering::Relaxed)),
            Ability::Begin => Some(false),
            Ability::Pins => Some(true),
            Ability::Steer => Some(self.remote_control.load(Ordering::Relaxed)),
            _ => None,
        }
    }
    fn ask(&self, ask: Ask) -> Result<serde_json::Value, String> {
        if let Ask::History { project } = &ask
            && project == "langsam"
        {
            std::thread::sleep(Duration::from_millis(600));
        }
        if let Ask::History { project } = &ask
            && project == "riesig"
        {
            return Ok("x".repeat(400_000).into());
        }
        Ok(serde_json::json!({ "got": ask }))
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
    news: Arc<watch::Sender<News>>,
}

async fn desktop(devices: Vec<PairedDevice>) -> Setup {
    let (events, _) = broadcast::channel(16);
    let saved = Arc::new(Mutex::new(devices.clone()));
    let store = Arc::clone(&saved);
    let answers = Arc::new(Mutex::new(Vec::new()));
    let remote_control = Arc::new(AtomicBool::new(false));
    let started = Arc::new(Mutex::new(Vec::new()));
    let stopped = Arc::new(Mutex::new(Vec::new()));
    let news = Arc::new(watch::channel(News::default()).0);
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
            news: Arc::clone(&news),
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
        news,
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
    // Ohne aktivierte Fernsteuerung wird die Antwort abgewiesen.
    link.send(answer.clone()).await.unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), link.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        msg,
        ToCompanion::Error {
            message: "Fernsteuerung ist am Desktop deaktiviert.".into()
        }
    );
    assert!(s.answers.lock().unwrap().is_empty());

    s.remote_control.store(true, Ordering::Relaxed);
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
                product: true,
                product_waits: false,
                product_resumes: None,
                ..ProjectBrief::default()
            }],
            remote_control: false,
            abilities: [
                ("history".into(), true),
                ("follow-up".into(), false),
                ("begin".into(), false),
                ("pins".into(), true),
                ("steer".into(), false)
            ]
            .into(),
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

async fn ask(phone: &mut CompanionLink, id: u64, ask: serde_json::Value) {
    phone.send(ToDesktop::Ask { id, ask }).await.unwrap();
}

#[tokio::test]
async fn anfragen_brauchen_ihre_freigabe() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();

    phone.send(ToDesktop::Projects).await.unwrap();
    let ToCompanion::Projects { abilities, .. } = phone.recv().await.unwrap() else {
        panic!("Projekte erwartet");
    };
    assert_eq!(abilities.get("history"), Some(&true));
    assert_eq!(abilities.get("follow-up"), Some(&false));

    let follow = serde_json::json!({"what": "follow-up", "conversation": "a-1", "text": "Weiter"});
    ask(&mut phone, 1, follow.clone()).await;
    let ToCompanion::Reply { id, data, error } = phone.recv().await.unwrap() else {
        panic!("Antwort erwartet");
    };
    assert_eq!((id, data), (1, None));
    assert!(error.unwrap().contains("nicht freigegeben"));

    d.remote_control.store(true, Ordering::Relaxed);
    ask(&mut phone, 2, follow.clone()).await;
    let ToCompanion::Reply { id, data, error } = phone.recv().await.unwrap() else {
        panic!("Antwort erwartet");
    };
    assert_eq!((id, error), (2, None));
    assert_eq!(data.unwrap()["got"], follow);
}

#[tokio::test]
async fn unbekanntes_wird_abgelehnt_und_die_verbindung_bleibt() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    ask(&mut phone, 1, serde_json::json!({"what": "beamen"})).await;
    assert!(matches!(
        phone.recv().await.unwrap(),
        ToCompanion::Reply {
            id: 1,
            data: None,
            error: Some(_)
        }
    ));
    phone.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(
        phone.recv().await.unwrap(),
        ToCompanion::Status(_)
    ));
}

#[tokio::test]
async fn langsame_anfrage_haelt_nichts_auf() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    ask(
        &mut phone,
        1,
        serde_json::json!({"what": "history", "project": "langsam"}),
    )
    .await;
    ask(
        &mut phone,
        2,
        serde_json::json!({"what": "history", "project": "p"}),
    )
    .await;
    let mut order = Vec::new();
    for _ in 0..2 {
        if let ToCompanion::Reply { id, .. } = phone.recv().await.unwrap() {
            order.push(id);
        }
    }
    assert_eq!(order, [2, 1]);
}

/// Was eine Handy-Version vor ADR-0078 versteht. Neue Felder darf sie übergehen,
/// eine neue Art von Nachricht würde sie trennen.
#[tokio::test]
async fn aelteres_handy_versteht_alles_was_es_ungefragt_bekommt() {
    #[derive(serde::Deserialize)]
    #[serde(tag = "type", rename_all = "kebab-case")]
    #[allow(dead_code)]
    enum Old {
        Status {
            desktop: String,
            sessions: Vec<OldSession>,
        },
        Event {
            session: u64,
            event: serde_json::Value,
        },
        Projects {
            projects: Vec<ProjectBrief>,
            remote_control: bool,
        },
        ActionResult {
            ok: bool,
            session: Option<u64>,
            message: String,
        },
    }
    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct OldSession {
        id: u64,
        task: String,
        running: bool,
        flow: bool,
        open: Vec<serde_json::Value>,
    }

    let d = desktop(vec![]).await;
    d.remote_control.store(true, Ordering::Relaxed);
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    phone.send(ToDesktop::Subscribe).await.unwrap();
    phone.send(ToDesktop::Status).await.unwrap();
    phone.send(ToDesktop::Projects).await.unwrap();
    phone.send(ToDesktop::Stop { session: 7 }).await.unwrap();
    for _ in 0..3 {
        let raw = serde_json::to_string(&phone.recv().await.unwrap()).unwrap();
        serde_json::from_str::<Old>(&raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
    }
    d.events
        .send((7, serde_json::json!({"kind": "text", "text": "Hallo"})))
        .unwrap();
    let raw = serde_json::to_string(&phone.recv().await.unwrap()).unwrap();
    serde_json::from_str::<Old>(&raw).unwrap();
    d.news.send_modify(|news| {
        news.status += 1;
        news.projects += 1;
    });
    for _ in 0..2 {
        let raw = serde_json::to_string(&told(&mut phone).await).unwrap();
        serde_json::from_str::<Old>(&raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn zu_grosse_antwort_trennt_nicht() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut link = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    let big = serde_json::json!({"what": "history", "project": "riesig"});
    ask(&mut link, 1, big).await;
    let reply = link.recv().await.unwrap();
    assert!(
        matches!(&reply, ToCompanion::Reply { id: 1, error: Some(e), .. } if e.contains("zu viel")),
        "{reply:?}"
    );
    ask(
        &mut link,
        2,
        serde_json::json!({"what": "history", "project": "a"}),
    )
    .await;
    let reply = link.recv().await.unwrap();
    assert!(matches!(
        reply,
        ToCompanion::Reply {
            id: 2,
            error: None,
            ..
        }
    ));
}

/// Das Handy war kurz weg, inzwischen lief mehr, als der Puffer fasst.
#[tokio::test]
async fn nach_verpassten_ereignissen_kommt_der_stand_von_selbst() {
    let s = desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut link = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    link.send(ToDesktop::Subscribe).await.unwrap();
    while s.events.receiver_count() == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Ohne Pause dazwischen kommt der Desktop nicht zum Verschicken.
    for n in 0..60 {
        s.events.send((7, serde_json::json!({ "n": n }))).unwrap();
    }
    let status = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let ToCompanion::Status(status) = link.recv().await.unwrap() {
                return status;
            }
        }
    })
    .await
    .expect("Stand erwartet");
    assert_eq!(status.sessions[0].open.len(), 1);
    link.close().await;
    s.desktop.shutdown().await;
}

/// Die nächste Nachricht, die der Rechner ungefragt schickt.
async fn told(phone: &mut CompanionLink) -> ToCompanion {
    tokio::time::timeout(Duration::from_secs(10), phone.recv())
        .await
        .expect("Nachricht erwartet")
        .unwrap()
}

#[tokio::test]
async fn neues_kommt_ohne_nachfrage() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    // Wer nicht mitliest, bekommt nichts.
    assert_eq!(d.news.receiver_count(), 0);
    phone.send(ToDesktop::Subscribe).await.unwrap();
    // Ein zweites Mal ändert nichts.
    phone.send(ToDesktop::Subscribe).await.unwrap();
    phone.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(told(&mut phone).await, ToCompanion::Status(_)));
    assert_eq!(d.news.receiver_count(), 1);

    d.news.send_modify(|news| news.projects += 1);
    let ToCompanion::Projects { projects, .. } = told(&mut phone).await else {
        panic!("Projekte erwartet");
    };
    assert_eq!(projects[0].id, "proj-1");
    d.news.send_modify(|news| news.status += 1);
    let ToCompanion::Status(status) = told(&mut phone).await else {
        panic!("Stand erwartet");
    };
    assert_eq!((status.paused.len(), status.paused[0].at), (1, Some(1_060)));

    // Mit der Verbindung endet auch das Melden.
    phone.close().await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while d.news.receiver_count() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Das Melden endet");
}

#[test]
fn weitermachen_braucht_die_freigabe_fuer_nachrichten() {
    let resume: Ask = serde_json::from_value(
        serde_json::json!({"what": "resume", "id": "a-1", "text": "Weiter"}),
    )
    .unwrap();
    assert_eq!(resume.needs(), Ability::FollowUp);
}

#[test]
fn erklaeren_nennt_nur_kennungen_und_braucht_die_passende_freigabe() {
    let request: Ask = serde_json::from_value(serde_json::json!({
        "what": "explain-request", "session": 7, "request": "r1", "question": 0, "language": "de",
    }))
    .unwrap();
    assert_eq!(request.needs(), Ability::Explain);
    let picture: Ask = serde_json::from_value(serde_json::json!({
        "what": "explain-picture", "project": "p", "seen": "ab", "question": 1, "language": "en",
    }))
    .unwrap();
    assert_eq!(picture.needs(), Ability::Decide);
}

#[tokio::test]
async fn ohne_freigabe_beginnt_kein_produkt() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    let begin = Ask::Begin {
        key: "0123456789abcdef".into(),
        name: "Rezepte".into(),
        idea: "Ein Rezeptbuch".into(),
        language: "de".into(),
        photos: vec![],
    };
    let photo = Ask::BeginPhoto {
        key: "0123456789abcdef".into(),
        photo: "aaaaaaaa".into(),
        from: 0,
        total: 3,
        data: "AAAA".into(),
    };
    for (id, what) in [(1, begin), (2, photo)] {
        ask(&mut phone, id, serde_json::to_value(what).unwrap()).await;
        let ToCompanion::Reply { data, error, .. } = phone.recv().await.unwrap() else {
            panic!("Antwort erwartet")
        };
        assert_eq!(data, None);
        assert!(error.unwrap().contains("nicht freigegeben"));
    }
}

#[tokio::test]
async fn pins_lenkt_nur_wer_darf() {
    let d = desktop(vec![]).await;
    let ticket = d.desktop.begin_pairing(Duration::from_secs(60)).await;
    let mut phone = connect(&ticket, new_secret_key(), Some(ticket.code.clone()))
        .await
        .unwrap();
    let project = "proj-1".to_string();
    let look = Ask::Pins {
        project: project.clone(),
    };
    let steer = [
        Ask::PinNote {
            project: project.clone(),
            pin: 1,
            text: "Blau".into(),
        },
        Ask::PinStop {
            project: project.clone(),
            pin: None,
        },
        Ask::PinGoOn {
            project,
            pin: Some(1),
        },
    ];
    let mut id = 0;
    // Ansehen geht immer, lenken erst mit erlaubter Fernsteuerung.
    for allowed in [false, true] {
        d.remote_control.store(allowed, Ordering::Relaxed);
        for (what, answered) in
            std::iter::once((&look, true)).chain(steer.iter().map(|a| (a, allowed)))
        {
            id += 1;
            let what = serde_json::to_value(what).unwrap();
            ask(&mut phone, id, what.clone()).await;
            let ToCompanion::Reply { data, error, .. } = phone.recv().await.unwrap() else {
                panic!("Antwort erwartet")
            };
            if answered {
                assert_eq!(data.unwrap()["got"], what);
            } else {
                assert_eq!(data, None);
                assert!(error.unwrap().contains("nicht freigegeben"));
            }
        }
    }
}
