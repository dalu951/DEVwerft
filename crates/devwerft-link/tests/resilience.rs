//! Resilienz-, Ticket-, Ableitungs- und Protokolltests für `devwerft-link`
//! (ADR-0078, ADR-0103). Ausschließlich lokale `iroh`-Endpunkte ohne externes Netz.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use devwerft_link::{
    ALPN, Ability, Ask, CompanionLink, DesktopLink, DesktopState, DesktopStatus, LinkError,
    MAX_LINE, Network, News, OnlineBrief, PairedDevice, PausedWork, PinsBrief, ProductStep,
    ProjectBrief, RemoteStartKind, SecretKey, SessionSummary, Ticket, ToCompanion, ToDesktop,
    new_secret_key, validate_relay_url,
};
use iroh::Endpoint;
use iroh::RelayMode;
use iroh::endpoint::presets;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::{broadcast, watch};

type AskLog = Arc<Mutex<Vec<Ask>>>;

struct FakeState {
    events: broadcast::Sender<(u64, serde_json::Value)>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
    remote_control: Arc<AtomicBool>,
    abilities: Arc<Mutex<BTreeMap<Ability, Option<bool>>>>,
    asks: AskLog,
    ask_error: Arc<Mutex<Option<String>>>,
    slow_delay_ms: Arc<AtomicUsize>,
    reply_size: Arc<AtomicUsize>,
    paused: Arc<Mutex<Vec<PausedWork>>>,
    projects: Arc<Mutex<Vec<ProjectBrief>>>,
    news: Arc<watch::Sender<News>>,
}

impl DesktopState for FakeState {
    fn sessions(&self) -> Vec<SessionSummary> {
        vec![SessionSummary {
            id: 7,
            task: "Kopplung prüfen".into(),
            running: true,
            flow: false,
            conversation: Some("c-1".into()),
            open: vec![],
            progress: vec![],
        }]
    }

    fn paused(&self) -> Vec<PausedWork> {
        self.paused.lock().unwrap().clone()
    }

    fn news(&self) -> watch::Receiver<News> {
        self.news.subscribe()
    }

    fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)> {
        self.events.subscribe()
    }

    fn answer(&self, session: u64, request: &str, answer: serde_json::Value) -> Result<(), String> {
        self.answers
            .lock()
            .unwrap()
            .push((session, request.to_string(), answer));
        Ok(())
    }

    fn projects(&self) -> Vec<ProjectBrief> {
        self.projects.lock().unwrap().clone()
    }

    fn remote_control_enabled(&self) -> bool {
        self.remote_control.load(Ordering::Relaxed)
    }

    fn start_remote(
        &self,
        _project_id: &str,
        _kind: RemoteStartKind,
        _task: &str,
        _harness: Option<&str>,
    ) -> Result<u64, String> {
        Ok(99)
    }

    fn stop_session(&self, _session: u64) -> Result<(), String> {
        Ok(())
    }

    fn allows(&self, ability: Ability) -> Option<bool> {
        self.abilities
            .lock()
            .unwrap()
            .get(&ability)
            .copied()
            .flatten()
    }

    fn ask(&self, ask: Ask) -> Result<serde_json::Value, String> {
        self.asks.lock().unwrap().push(ask.clone());
        let delay = self.slow_delay_ms.load(Ordering::Relaxed);
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay as u64));
        }
        if let Some(err) = self.ask_error.lock().unwrap().clone() {
            return Err(err);
        }
        let target = self.reply_size.load(Ordering::Relaxed);
        if target > 0 {
            // Ein JSON-String hat zwei Anführungszeichen; so trifft die Serialisierung exakt `target`.
            return Ok(serde_json::Value::String(
                "a".repeat(target.saturating_sub(2)),
            ));
        }
        Ok(serde_json::json!({ "echo": ask }))
    }
}

struct Setup {
    desktop: DesktopLink,
    saved: Arc<Mutex<Vec<PairedDevice>>>,
    answers: Arc<Mutex<Vec<(u64, String, serde_json::Value)>>>,
    remote_control: Arc<AtomicBool>,
    abilities: Arc<Mutex<BTreeMap<Ability, Option<bool>>>>,
    asks: AskLog,
    ask_error: Arc<Mutex<Option<String>>>,
    slow_delay_ms: Arc<AtomicUsize>,
    reply_size: Arc<AtomicUsize>,
    paused: Arc<Mutex<Vec<PausedWork>>>,
    projects: Arc<Mutex<Vec<ProjectBrief>>>,
    news: Arc<watch::Sender<News>>,
}

async fn start_desktop(devices: Vec<PairedDevice>) -> Setup {
    let (events, _) = broadcast::channel(16);
    let saved = Arc::new(Mutex::new(devices.clone()));
    let store = Arc::clone(&saved);
    let answers = Arc::new(Mutex::new(Vec::new()));
    let remote_control = Arc::new(AtomicBool::new(false));
    let abilities = Arc::new(Mutex::new(BTreeMap::new()));
    let asks = Arc::new(Mutex::new(Vec::new()));
    let ask_error = Arc::new(Mutex::new(None));
    let slow_delay_ms = Arc::new(AtomicUsize::new(0));
    let reply_size = Arc::new(AtomicUsize::new(0));
    let paused = Arc::new(Mutex::new(Vec::new()));
    let projects = Arc::new(Mutex::new(vec![ProjectBrief {
        id: "proj-1".into(),
        name: "DEVwerft".into(),
        branch: Some("main".into()),
        dirty: 0,
        running: 1,
        product: true,
        product_waits: false,
        product_resumes: None,
        online: None,
        pins: None,
    }]));
    let news = Arc::new(watch::channel(News::default()).0);

    let desktop = DesktopLink::start(
        new_secret_key(),
        "Test-PC".into(),
        devices,
        move |list| *store.lock().unwrap() = list.to_vec(),
        Arc::new(FakeState {
            events,
            answers: Arc::clone(&answers),
            remote_control: Arc::clone(&remote_control),
            abilities: Arc::clone(&abilities),
            asks: Arc::clone(&asks),
            ask_error: Arc::clone(&ask_error),
            slow_delay_ms: Arc::clone(&slow_delay_ms),
            reply_size: Arc::clone(&reply_size),
            paused: Arc::clone(&paused),
            projects: Arc::clone(&projects),
            news: Arc::clone(&news),
        }),
        Network::LocalOnly,
    )
    .await
    .unwrap();

    Setup {
        desktop,
        saved,
        answers,
        remote_control,
        abilities,
        asks,
        ask_error,
        slow_delay_ms,
        reply_size,
        paused,
        projects,
        news,
    }
}

fn paired_entry(key: &SecretKey, name: &str) -> PairedDevice {
    PairedDevice {
        id: key.public().to_string(),
        name: name.into(),
        paired_at: 1_700_000_000,
    }
}

fn bare_ticket(desktop: &DesktopLink) -> Ticket {
    Ticket {
        addr: desktop.addr(),
        code: String::new(),
        desktop: String::new(),
    }
}

async fn connect(
    ticket: &Ticket,
    key: SecretKey,
    device: &str,
    code: Option<String>,
) -> Result<CompanionLink, LinkError> {
    CompanionLink::connect(key, ticket.addr.clone(), device, code, Network::LocalOnly).await
}

/// Roher lokaler `iroh`-Stream, um ungültige/überlange Frames und Vorab-Nachrichten zu testen.
async fn open_raw_stream(
    key: SecretKey,
    addr: iroh::EndpointAddr,
) -> (
    Endpoint,
    iroh::endpoint::Connection,
    iroh::endpoint::SendStream,
    BufReader<iroh::endpoint::RecvStream>,
) {
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let conn = endpoint.connect(addr, ALPN).await.unwrap();
    let (send, recv) = conn.open_bi().await.unwrap();
    (endpoint, conn, send, BufReader::new(recv))
}

async fn read_line_or_err(recv: &mut BufReader<iroh::endpoint::RecvStream>) -> Result<String, ()> {
    let mut line = String::new();
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        recv.take((MAX_LINE + 1) as u64).read_line(&mut line),
    )
    .await;
    match res {
        Ok(Ok(n)) if n > 0 && line.ends_with('\n') => Ok(line),
        _ => Err(()),
    }
}

async fn send_raw_hello(
    send: &mut iroh::endpoint::SendStream,
    recv: &mut BufReader<iroh::endpoint::RecvStream>,
) {
    send.write_all(br#"{"type":"hello","device":"Roh-Client","extra_future":true}"#)
        .await
        .unwrap();
    send.write_all(b"\n").await.unwrap();
    let welcome = read_line_or_err(recv).await.expect("Welcome erwartet");
    let msg: ToCompanion = serde_json::from_str(&welcome).unwrap();
    assert!(matches!(msg, ToCompanion::Welcome { .. }), "{msg:?}");
}

// =============================================================================
// 1. Tickets, Ablauf, Ersetzen, Abbruch und Relay-URLs
// =============================================================================

#[test]
fn ticket_lehnt_leere_falsche_und_manipulierte_eingaben_ab() {
    let key = new_secret_key();
    let valid = Ticket {
        addr: iroh::EndpointAddr::new(key.public()),
        code: "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ".into(),
        desktop: "Werkstatt".into(),
    };
    let json = serde_json::to_vec(&valid).unwrap();
    let encoded_standard = format!("DEVWERFT1:{}", STANDARD.encode(&json));
    let encoded_padded = format!("DEVWERFT1:{}", URL_SAFE.encode(&json));
    let mut truncated_json = json.clone();
    truncated_json.truncate(json.len() / 2);
    let mut trailing_json = json.clone();
    trailing_json.extend_from_slice(b" garbage");

    let mut invalid_inputs = vec![
        String::new(),
        "   \n\t  ".into(),
        "DEVWERFT1:".into(),
        "devwerft1:abc".into(),
        "DEVWERFT2:abc".into(),
        "DEVWERFT1:!!!".into(),
        "https://example.org".into(),
        format!("DEVWERFT1:{}", URL_SAFE_NO_PAD.encode(b"{}")),
        format!("DEVWERFT1:{}", URL_SAFE_NO_PAD.encode(b"[]")),
        format!("DEVWERFT1:{}", URL_SAFE_NO_PAD.encode(&truncated_json)),
        format!("DEVWERFT1:{}", URL_SAFE_NO_PAD.encode(&trailing_json)),
        format!(
            "DEVWERFT1:{}",
            URL_SAFE_NO_PAD.encode(br#"{"addr":123,"code":"A","desktop":"B"}"#)
        ),
        format!(
            "DEVWERFT1:{}",
            URL_SAFE_NO_PAD.encode(br#"{"addr":"bad","code":"A","desktop":"B"}"#)
        ),
        encoded_padded,
    ];
    // STANDARD kann sich bei bestimmten Payloads von URL_SAFE_NO_PAD unterscheiden.
    if encoded_standard != valid.encode() {
        invalid_inputs.push(encoded_standard);
    }

    // Jedes einzelne Byte kippen: darf nie zu einem gültigen abweichenden Ticket führen.
    let raw_encoded = valid.encode();
    let prefix_len = "DEVWERFT1:".len();
    for pos in [
        prefix_len,
        prefix_len + 10,
        raw_encoded.len() / 2,
        raw_encoded.len() - 2,
    ] {
        let mut chars: Vec<char> = raw_encoded.chars().collect();
        chars[pos] = if chars[pos] == 'A' { 'B' } else { 'A' };
        let flipped: String = chars.into_iter().collect();
        if let Ok(decoded) = Ticket::decode(&flipped) {
            assert_ne!(decoded, valid);
        }
    }

    // Explizit ungültiges Base64-Ende anhängen.
    invalid_inputs.push(format!("{raw_encoded}="));
    invalid_inputs.push(format!("{raw_encoded}/"));
    invalid_inputs.push(format!("{raw_encoded}+"));

    for bad in invalid_inputs {
        assert_eq!(
            Ticket::decode(&bad),
            Err(LinkError::InvalidTicket),
            "sollte ablehnen: {bad}"
        );
    }
}

#[test]
fn ticket_groessengrenze_wird_eingehalten() {
    let key = new_secret_key();
    let base = Ticket {
        addr: iroh::EndpointAddr::new(key.public()),
        code: "2345-6789".into(),
        desktop: String::new(),
    };
    let base_len = serde_json::to_vec(&base).unwrap().len();

    // Exakt auf bzw. knapp unter 8 KiB Base64-Rumpf finden.
    let mut fit_len = 0usize;
    for desktop_len in 5500..6200 {
        let t = Ticket {
            desktop: "D".repeat(desktop_len),
            ..base.clone()
        };
        let body_len = t.encode().len() - "DEVWERFT1:".len();
        if body_len <= 8 * 1024 {
            fit_len = desktop_len;
        } else {
            break;
        }
    }
    assert!(fit_len > base_len);

    let at_limit = Ticket {
        desktop: "D".repeat(fit_len),
        ..base.clone()
    };
    assert!(at_limit.encode().len() - "DEVWERFT1:".len() <= 8 * 1024);
    assert_eq!(Ticket::decode(&at_limit.encode()), Ok(at_limit));

    let over_limit = Ticket {
        desktop: "D".repeat(fit_len + 16),
        ..base
    };
    assert!(over_limit.encode().len() - "DEVWERFT1:".len() > 8 * 1024);
    assert_eq!(
        Ticket::decode(&over_limit.encode()),
        Err(LinkError::InvalidTicket)
    );
}

#[test]
fn ticket_mit_whitespace_und_unicode_funktioniert() {
    let key = new_secret_key();
    let ticket = Ticket {
        addr: iroh::EndpointAddr::new(key.public()),
        code: "ABCD-2345-EFGH-6789-JKLM-NPQR".into(),
        desktop: "Büro-PC 🚀 äöüß".into(),
    };
    let wrapped = format!("\n  \t{}\r\n ", ticket.encode());
    assert_eq!(Ticket::decode(&wrapped), Ok(ticket));
}

#[tokio::test]
async fn ticket_mit_manipuliertem_oder_leerem_code_scheitert() {
    let s = start_desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;

    let mut one_char_changed = ticket.code.clone();
    let replacement = if one_char_changed.starts_with('A') {
        'B'
    } else {
        'A'
    };
    one_char_changed.replace_range(0..1, &replacement.to_string());

    let tampered_codes = [
        String::new(),
        one_char_changed,
        ticket.code.to_lowercase(),
        format!(" {} ", ticket.code),
    ];

    for bad_code in tampered_codes {
        let mut tampered = ticket.clone();
        tampered.code = bad_code;
        let decoded = Ticket::decode(&tampered.encode()).unwrap();
        let err = connect(
            &decoded,
            new_secret_key(),
            "Handy",
            Some(decoded.code.clone()),
        )
        .await
        .err()
        .unwrap();
        assert!(matches!(err, LinkError::Rejected(_)), "unerwartet: {err:?}");
    }
    assert!(s.saved.lock().unwrap().is_empty());
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn abgelaufenes_ersetztes_und_abgebrochenes_ticket_gilt_nicht() {
    let s = start_desktop(vec![]).await;

    // 1. Abgelaufenes Ticket
    let expired = s.desktop.begin_pairing(Duration::from_millis(1)).await;
    tokio::time::sleep(Duration::from_millis(25)).await;
    assert!(!s.desktop.pairing_active());
    let err = connect(&expired, new_secret_key(), "A", Some(expired.code.clone()))
        .await
        .err()
        .unwrap();
    assert!(
        matches!(err, LinkError::Rejected(ref r) if r.contains("abgelaufen")),
        "{err:?}"
    );

    // 2. Neues Ticket macht das vorherige ungültig
    let first = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    let second = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    assert_ne!(first.code, second.code);
    let err = connect(&first, new_secret_key(), "B", Some(first.code.clone()))
        .await
        .err()
        .unwrap();
    assert!(
        matches!(err, LinkError::Rejected(ref r) if r.contains("stimmt nicht")),
        "{err:?}"
    );

    // 3. Abbruch beendet die Kopplung sofort
    s.desktop.cancel_pairing();
    assert!(!s.desktop.pairing_active());
    let err = connect(&second, new_secret_key(), "C", Some(second.code.clone()))
        .await
        .err()
        .unwrap();
    assert!(
        matches!(err, LinkError::Rejected(ref r) if r.contains("keine Kopplung")),
        "{err:?}"
    );

    assert!(s.saved.lock().unwrap().is_empty());
    s.desktop.shutdown().await;
}

#[test]
fn relay_url_lehnt_unsichere_und_fehlerhafte_adressen_ab() {
    for ok in [
        "https://relay.example.org",
        "  https://relay.example.org:8443/pfad  ",
        "http://localhost",
        "http://localhost:3340",
        "http://LOCALHOST:3340",
        "http://127.0.0.1:3340",
        "http://[::1]:3340",
    ] {
        assert!(validate_relay_url(ok).is_ok(), "sollte gelten: {ok}");
    }

    for bad in [
        "",
        "   ",
        "http://relay.example.org",
        "http://0.0.0.0:3340",
        "http://127.0.0.2:3340",
        "http://localhost.evil.example",
        "http://127.0.0.1.evil.example",
        "ftp://relay.example.org",
        "ws://relay.example.org",
        "wss://relay.example.org",
        "file:///etc/passwd",
        "https://user:pass@relay.example.org",
        "https://user@relay.example.org",
        "https://:pass@relay.example.org",
        "http://user@localhost:3340",
        "keine-url",
    ] {
        assert!(validate_relay_url(bad).is_err(), "sollte ablehnen: {bad}");
    }
}

#[tokio::test]
async fn custom_relay_mit_ungueltiger_url_scheitert_sofort() {
    let key = new_secret_key();
    let target = iroh::EndpointAddr::new(new_secret_key().public());
    let err = CompanionLink::connect(
        key.clone(),
        target,
        "Test",
        None,
        Network::CustomRelay("http://unsicher.example".into()),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(err, LinkError::Protocol(_)), "{err:?}");

    let (events, _) = broadcast::channel(1);
    let err = DesktopLink::start(
        key,
        "PC".into(),
        vec![],
        |_| {},
        Arc::new(FakeState {
            events,
            answers: Arc::new(Mutex::new(Vec::new())),
            remote_control: Arc::new(AtomicBool::new(false)),
            abilities: Arc::new(Mutex::new(BTreeMap::new())),
            asks: Arc::new(Mutex::new(Vec::new())),
            ask_error: Arc::new(Mutex::new(None)),
            slow_delay_ms: Arc::new(AtomicUsize::new(0)),
            reply_size: Arc::new(AtomicUsize::new(0)),
            paused: Arc::new(Mutex::new(Vec::new())),
            projects: Arc::new(Mutex::new(Vec::new())),
            news: Arc::new(watch::channel(News::default()).0),
        }),
        Network::CustomRelay("https://user:pass@relay.example".into()),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(err, LinkError::Protocol(_)), "{err:?}");
}

#[tokio::test]
async fn geraetename_wird_getrimmt_und_utf8_sicher_gekuerzt() {
    let s = start_desktop(vec![]).await;

    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    let link = connect(
        &ticket,
        new_secret_key(),
        "   \t  ",
        Some(ticket.code.clone()),
    )
    .await
    .unwrap();
    link.close().await;

    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    let long_name = "ä🚀".repeat(50);
    let link = connect(
        &ticket,
        new_secret_key(),
        &long_name,
        Some(ticket.code.clone()),
    )
    .await
    .unwrap();
    link.close().await;

    let saved = s.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].name, "Handy");
    assert_eq!(saved[1].name.chars().count(), 60);
    assert!(saved[1].name.starts_with("ä🚀"));
    s.desktop.shutdown().await;
}

// =============================================================================
// 2. Ability-Gating (alle 9 Ability-Werte und alle 20 Ask-Varianten)
// =============================================================================

fn all_ask_samples() -> Vec<Ask> {
    vec![
        Ask::History {
            project: "proj-1".into(),
        },
        Ask::Conversation {
            id: "c-1".into(),
            from: Some(0),
            before: None,
        },
        Ask::FollowUp {
            conversation: "c-1".into(),
            text: "Weiter".into(),
        },
        Ask::Withdraw {
            conversation: "c-1".into(),
            message: "m-1".into(),
        },
        Ask::SendWaiting {
            conversation: "c-1".into(),
        },
        Ask::Resume {
            id: "c-1".into(),
            text: "Jetzt weiter".into(),
        },
        Ask::Product {
            project: "proj-1".into(),
        },
        Ask::ProductPicture {
            project: "proj-1".into(),
            name: "screen.png".into(),
            from: 0,
        },
        Ask::ProductStep {
            project: "proj-1".into(),
            step: ProductStep::Continue,
        },
        Ask::ExplainPicture {
            project: "proj-1".into(),
            seen: "abc".into(),
            question: 0,
            language: "de".into(),
        },
        Ask::Changes {
            project: "proj-1".into(),
        },
        Ask::Change {
            project: "proj-1".into(),
            key: "file-1".into(),
        },
        Ask::Checks {
            project: "proj-1".into(),
        },
        Ask::ExplainRequest {
            session: 7,
            request: "r-1".into(),
            question: 0,
            language: "de".into(),
        },
        Ask::Begin {
            key: "0123456789abcdef".into(),
            name: "Rezepte".into(),
            idea: "Kochbuch".into(),
            language: "de".into(),
            photos: vec![],
        },
        Ask::BeginPhoto {
            key: "0123456789abcdef".into(),
            photo: "p-1".into(),
            from: 0,
            total: 1,
            data: "AAAA".into(),
        },
        Ask::Pins {
            project: "proj-1".into(),
        },
        Ask::PinNote {
            project: "proj-1".into(),
            pin: 1,
            text: "Blau".into(),
        },
        Ask::PinStop {
            project: "proj-1".into(),
            pin: None,
        },
        Ask::PinGoOn {
            project: "proj-1".into(),
            pin: Some(1),
        },
    ]
}

#[tokio::test]
async fn alle_faehigkeiten_werden_bei_deaktivierung_und_fehlendem_support_abgewiesen() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    let ticket = bare_ticket(&s.desktop);
    let mut link = connect(&ticket, phone, "Pixel", None).await.unwrap();
    let samples = all_ask_samples();
    let mut next_id = 1u64;

    // Sicherstellen, dass jedes `Ability` mindestens eine Beispiel-Anfrage abdeckt.
    for ability in Ability::ALL {
        assert!(
            samples.iter().any(|a| a.needs() == ability),
            "fehlt für {ability:?}"
        );
    }

    // Fall A: `allows == None` -> Fähigkeit fehlt in `Projects::abilities` und wird abgelehnt.
    s.abilities.lock().unwrap().clear();
    link.send(ToDesktop::Projects).await.unwrap();
    let ToCompanion::Projects { abilities, .. } = link.recv().await.unwrap() else {
        panic!("Projects erwartet");
    };
    assert!(abilities.is_empty());

    for ask in &samples {
        let id = next_id;
        next_id += 1;
        link.send(ToDesktop::Ask {
            id,
            ask: serde_json::to_value(ask).unwrap(),
        })
        .await
        .unwrap();
        let ToCompanion::Reply {
            id: got_id,
            data,
            error,
        } = link.recv().await.unwrap()
        else {
            panic!("Reply erwartet");
        };
        assert_eq!((got_id, data), (id, None));
        assert!(error.unwrap().contains("zu alt"), "{ask:?}");
    }
    assert!(s.asks.lock().unwrap().is_empty());

    // Fall B: `allows == Some(false)` -> explizit verweigert, `state.ask` wird nicht gerufen.
    for ability in Ability::ALL {
        s.abilities.lock().unwrap().insert(ability, Some(false));
    }
    link.send(ToDesktop::Projects).await.unwrap();
    let ToCompanion::Projects { abilities, .. } = link.recv().await.unwrap() else {
        panic!("Projects erwartet");
    };
    assert_eq!(abilities.len(), Ability::ALL.len());
    assert!(abilities.values().all(|v| !v));

    for ask in &samples {
        let id = next_id;
        next_id += 1;
        link.send(ToDesktop::Ask {
            id,
            ask: serde_json::to_value(ask).unwrap(),
        })
        .await
        .unwrap();
        let ToCompanion::Reply {
            id: got_id,
            data,
            error,
        } = link.recv().await.unwrap()
        else {
            panic!("Reply erwartet");
        };
        assert_eq!((got_id, data), (id, None));
        assert!(error.unwrap().contains("nicht freigegeben"), "{ask:?}");
    }
    assert!(s.asks.lock().unwrap().is_empty());

    // Fall C: Nur genau die benötigte Fähigkeit erlaubt -> genau diese Anfrage geht durch.
    for ability in Ability::ALL {
        s.abilities.lock().unwrap().insert(ability, Some(true));
        for other in Ability::ALL.into_iter().filter(|a| *a != ability) {
            s.abilities.lock().unwrap().insert(other, Some(false));
        }
        s.asks.lock().unwrap().clear();
        let mut expected_ok = 0usize;
        for ask in &samples {
            let id = next_id;
            next_id += 1;
            link.send(ToDesktop::Ask {
                id,
                ask: serde_json::to_value(ask).unwrap(),
            })
            .await
            .unwrap();
            let ToCompanion::Reply {
                id: got_id,
                data,
                error,
            } = link.recv().await.unwrap()
            else {
                panic!("Reply erwartet");
            };
            assert_eq!(got_id, id);
            if ask.needs() == ability {
                expected_ok += 1;
                assert!(error.is_none(), "{ask:?}: {error:?}");
                assert_eq!(data.unwrap()["echo"], serde_json::to_value(ask).unwrap());
            } else {
                assert!(data.is_none());
                assert!(error.unwrap().contains("nicht freigegeben"), "{ask:?}");
            }
        }
        assert_eq!(s.asks.lock().unwrap().len(), expected_ok);
    }

    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn fehler_aus_state_ask_trennt_die_verbindung_nicht() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    s.abilities
        .lock()
        .unwrap()
        .insert(Ability::History, Some(true));
    *s.ask_error.lock().unwrap() = Some("Projekt fehlt.".into());

    let mut link = connect(&bare_ticket(&s.desktop), phone, "Pixel", None)
        .await
        .unwrap();
    link.send(ToDesktop::Ask {
        id: 1,
        ask: serde_json::json!({"what": "history", "project": "p"}),
    })
    .await
    .unwrap();
    let ToCompanion::Reply { id, data, error } = link.recv().await.unwrap() else {
        panic!("Reply erwartet");
    };
    assert_eq!((id, data, error), (1, None, Some("Projekt fehlt.".into())));

    *s.ask_error.lock().unwrap() = None;
    link.send(ToDesktop::Ask {
        id: 2,
        ask: serde_json::json!({"what": "history", "project": "p"}),
    })
    .await
    .unwrap();
    let ToCompanion::Reply { id, data, error } = link.recv().await.unwrap() else {
        panic!("Reply erwartet");
    };
    assert_eq!((id, error), (2, None));
    assert!(data.is_some());

    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn fernsteuerung_aus_blockiert_start_und_stop_trotz_erlaubter_faehigkeiten() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    for ability in Ability::ALL {
        s.abilities.lock().unwrap().insert(ability, Some(true));
    }
    s.remote_control.store(false, Ordering::Relaxed);

    let mut link = connect(&bare_ticket(&s.desktop), phone, "Pixel", None)
        .await
        .unwrap();
    link.send(ToDesktop::Start {
        project_id: "proj-1".into(),
        kind: RemoteStartKind::Session,
        task: "Bau was".into(),
        harness: None,
    })
    .await
    .unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet");
    };
    assert!(!ok);
    assert_eq!(session, None);

    link.send(ToDesktop::Stop { session: 7 }).await.unwrap();
    let ToCompanion::ActionResult { ok, session, .. } = link.recv().await.unwrap() else {
        panic!("ActionResult erwartet");
    };
    assert!(!ok);
    assert_eq!(session, Some(7));

    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn fernsteuerung_aus_blockiert_antworten_trotz_erlaubter_faehigkeiten() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    for ability in Ability::ALL {
        s.abilities.lock().unwrap().insert(ability, Some(true));
    }
    s.remote_control.store(false, Ordering::Relaxed);

    let mut link = connect(&bare_ticket(&s.desktop), phone, "Pixel", None)
        .await
        .unwrap();

    for payload in [
        serde_json::json!({"kind": "allow"}),
        serde_json::json!({"kind": "deny", "message": "nein"}),
        serde_json::json!({"kind": "choose", "answers": {"Frage": "Antwort"}}),
    ] {
        link.send(ToDesktop::Answer {
            session: 7,
            request: "r1".into(),
            answer: payload,
        })
        .await
        .unwrap();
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
    }
    assert!(s.answers.lock().unwrap().is_empty());

    // Verbindung bleibt offen und erlaubt Antworten erst nach Opt-in.
    s.remote_control.store(true, Ordering::Relaxed);
    link.send(ToDesktop::Answer {
        session: 7,
        request: "r1".into(),
        answer: serde_json::json!({"kind": "allow"}),
    })
    .await
    .unwrap();
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), link.recv())
            .await
            .unwrap()
            .unwrap(),
        ToCompanion::Status(_)
    ));
    assert_eq!(
        s.answers.lock().unwrap().as_slice(),
        &[(7, "r1".to_string(), serde_json::json!({"kind": "allow"}))]
    );

    link.close().await;
    s.desktop.shutdown().await;
}

// =============================================================================
// 3. Rückwärts- und Vorwärtskompatibilität (ADR-0078, ADR-0103)
// =============================================================================

#[test]
fn aeltere_und_neuere_nachrichtenfelder_sind_kompatibel() {
    // DesktopStatus ohne `paused` -> leer, beim Senden ausgelassen.
    let status: DesktopStatus =
        serde_json::from_str(r#"{"desktop":"PC","sessions":[],"unbekannt":123}"#).unwrap();
    assert!(status.paused.is_empty());
    assert!(!serde_json::to_string(&status).unwrap().contains("paused"));

    // PausedWork mit Minimalfeldern und zukünftigem Feld.
    let paused: PausedWork = serde_json::from_str(
        r#"{"id":"a-1","task":"T","project":"P","agent":"Claude","zukunft":[1,2]}"#,
    )
    .unwrap();
    assert_eq!(
        (paused.session, paused.until, paused.at),
        (None, None, None)
    );

    // SessionSummary ohne optionale Felder; leeres `progress` wird ausgelassen.
    let session: SessionSummary =
        serde_json::from_str(r#"{"id":1,"task":"T","running":false,"neu":true}"#).unwrap();
    assert!(!session.flow);
    assert_eq!(session.conversation, None);
    assert!(session.open.is_empty());
    assert!(session.progress.is_empty());
    assert!(
        !serde_json::to_string(&session)
            .unwrap()
            .contains("progress")
    );

    // ProjectBrief ohne ADR-0103/0144-Felder lässt sie beim Senden weg.
    let brief: ProjectBrief = serde_json::from_str(r#"{"id":"p","name":"P","neu":"ja"}"#).unwrap();
    assert_eq!(
        (&brief.product_resumes, &brief.online, &brief.pins),
        (&None, &None, &None)
    );
    let raw_brief = serde_json::to_string(&brief).unwrap();
    assert!(!raw_brief.contains("product_resumes"));
    assert!(!raw_brief.contains("online"));
    assert!(!raw_brief.contains("pins"));

    // OnlineBrief / PinsBrief akzeptieren zukünftige Werte und Felder.
    let online: OnlineBrief =
        serde_json::from_str(r#"{"state":"neu-status","extra":true}"#).unwrap();
    assert_eq!(
        (online.state.as_str(), online.checked_at),
        ("neu-status", None)
    );
    let pins: PinsBrief = serde_json::from_str(r#"{"open":3,"extra":9}"#).unwrap();
    assert_eq!((pins.open, pins.running, pins.waits), (3, 0, 0));

    // ToCompanion-Varianten ohne optionale Felder.
    let projects: ToCompanion =
        serde_json::from_str(r#"{"type":"projects","projects":[],"remote_control":false}"#)
            .unwrap();
    assert!(matches!(projects, ToCompanion::Projects { abilities, .. } if abilities.is_empty()));

    let action: ToCompanion =
        serde_json::from_str(r#"{"type":"action-result","ok":true,"message":"ok"}"#).unwrap();
    assert!(matches!(
        action,
        ToCompanion::ActionResult { session: None, .. }
    ));

    let reply: ToCompanion = serde_json::from_str(r#"{"type":"reply","id":5}"#).unwrap();
    assert!(matches!(
        reply,
        ToCompanion::Reply {
            id: 5,
            data: None,
            error: None
        }
    ));

    // ToDesktop-Varianten ohne optionale Felder und mit Zusatzfeldern.
    let hello: ToDesktop =
        serde_json::from_str(r#"{"type":"hello","device":"H","future":1}"#).unwrap();
    assert!(matches!(hello, ToDesktop::Hello { code: None, .. }));

    let start: ToDesktop = serde_json::from_str(
        r#"{"type":"start","project_id":"p","kind":"flow","task":"T","future":true}"#,
    )
    .unwrap();
    assert!(matches!(start, ToDesktop::Start { harness: None, .. }));

    // Ask-Varianten mit weggelassenen optionalen Feldern und Zusatzfeldern.
    let resume: Ask =
        serde_json::from_str(r#"{"what":"resume","id":"a-1","text":"Weiter","extra":"x"}"#)
            .unwrap();
    assert_eq!(resume.needs(), Ability::FollowUp);

    let conv: Ask = serde_json::from_str(r#"{"what":"conversation","id":"c-1"}"#).unwrap();
    assert!(matches!(
        conv,
        Ask::Conversation {
            from: None,
            before: None,
            ..
        }
    ));

    let pic: Ask =
        serde_json::from_str(r#"{"what":"product-picture","project":"p","name":"a.png"}"#).unwrap();
    assert!(matches!(pic, Ask::ProductPicture { from: 0, .. }));

    let begin: Ask =
        serde_json::from_str(r#"{"what":"begin","key":"k","name":"N","idea":"I","language":"de"}"#)
            .unwrap();
    assert!(matches!(begin, Ask::Begin { photos, .. } if photos.is_empty()));

    let pin_stop: Ask = serde_json::from_str(r#"{"what":"pin-stop","project":"p"}"#).unwrap();
    assert!(matches!(pin_stop, Ask::PinStop { pin: None, .. }));

    let pin_go_on: Ask = serde_json::from_str(r#"{"what":"pin-go-on","project":"p"}"#).unwrap();
    assert!(matches!(pin_go_on, Ask::PinGoOn { pin: None, .. }));
}

#[tokio::test]
async fn unbekannte_nachricht_und_unbekannte_felder_ueber_echte_verbindung() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    s.abilities
        .lock()
        .unwrap()
        .insert(Ability::FollowUp, Some(true));

    let (ep, conn, mut send, mut recv) = open_raw_stream(phone, s.desktop.addr()).await;
    send_raw_hello(&mut send, &mut recv).await;

    // Unbekannte Nachricht wird mit Fehler beantwortet, Verbindung bleibt offen.
    send.write_all(br#"{"type":"zukunft","payload":{"a":1}}"#)
        .await
        .unwrap();
    send.write_all(b"\n").await.unwrap();
    let line = read_line_or_err(&mut recv).await.unwrap();
    let msg: ToCompanion = serde_json::from_str(&line).unwrap();
    assert!(matches!(msg, ToCompanion::Error { message } if message.contains("zu alt")));

    // Ask mit zusätzlichem unbekanntem Feld funktioniert.
    send.write_all(
        br#"{"type":"ask","id":1,"ask":{"what":"resume","id":"a-1","text":"Los","future_field":99}}"#,
    )
    .await
    .unwrap();
    send.write_all(b"\n").await.unwrap();
    let line = read_line_or_err(&mut recv).await.unwrap();
    let msg: ToCompanion = serde_json::from_str(&line).unwrap();
    assert!(matches!(
        msg,
        ToCompanion::Reply {
            id: 1,
            data: Some(_),
            error: None
        }
    ));

    // Ungültige Ask-Payloads (fehlendes Pflichtfeld, null, Zahl, Array, String) trennen nicht.
    let bad_asks = [
        serde_json::json!({"what": "history"}),
        serde_json::Value::Null,
        serde_json::json!(42),
        serde_json::json!([]),
        serde_json::json!("history"),
    ];
    for (idx, bad_ask) in bad_asks.into_iter().enumerate() {
        let id = 10 + idx as u64;
        let payload = serde_json::to_string(&ToDesktop::Ask { id, ask: bad_ask }).unwrap();
        send.write_all(payload.as_bytes()).await.unwrap();
        send.write_all(b"\n").await.unwrap();
        let line = read_line_or_err(&mut recv).await.unwrap();
        let msg: ToCompanion = serde_json::from_str(&line).unwrap();
        assert!(
            matches!(msg, ToCompanion::Reply { id: got, data: None, error: Some(_) } if got == id)
        );
    }

    // Status danach klappt weiterhin und lässt leeres `paused` weg.
    send.write_all(br#"{"type":"status"}"#).await.unwrap();
    send.write_all(b"\n").await.unwrap();
    let line = read_line_or_err(&mut recv).await.unwrap();
    assert!(!line.contains("paused"));
    let msg: ToCompanion = serde_json::from_str(&line).unwrap();
    assert!(matches!(msg, ToCompanion::Status(_)));

    conn.close(0u32.into(), b"ok");
    ep.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn news_sendet_adr_0103_felder_an_verbundenes_handy() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    let mut link = connect(&bare_ticket(&s.desktop), phone, "Pixel", None)
        .await
        .unwrap();
    link.send(ToDesktop::Subscribe).await.unwrap();
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));

    s.paused.lock().unwrap().push(PausedWork {
        id: "p-1".into(),
        session: Some(7),
        task: "Tests".into(),
        project: "DEVwerft".into(),
        agent: "Claude Code".into(),
        until: Some(2_000),
        at: Some(2_100),
    });
    s.projects.lock().unwrap()[0].product_resumes = Some(3_000);
    s.news.send_modify(|n| {
        n.status += 1;
        n.projects += 1;
    });

    let mut got_status = false;
    let mut got_projects = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !got_status || !got_projects {
            match link.recv().await.unwrap() {
                ToCompanion::Status(st) => {
                    assert_eq!(st.paused.len(), 1);
                    assert_eq!(st.paused[0].at, Some(2_100));
                    got_status = true;
                }
                ToCompanion::Projects { projects, .. } => {
                    assert_eq!(projects[0].product_resumes, Some(3_000));
                    got_projects = true;
                }
                other => panic!("unerwartete Nachricht: {other:?}"),
            }
        }
    })
    .await
    .expect("News-Push erwartet");

    link.close().await;
    s.desktop.shutdown().await;
}

// =============================================================================
// 4. Parallele Fehlversuche, Rate-Limiting, schnelles Wiederverbinden
// =============================================================================

#[tokio::test]
async fn vier_falsche_codes_erlauben_fuenften_richtigen_versuch() {
    let s = start_desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;
    for _ in 0..4 {
        let err = connect(&ticket, new_secret_key(), "Falsch", Some("ZZZZ".into()))
            .await
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::Rejected(r) if r.contains("stimmt nicht")));
    }
    assert!(s.desktop.pairing_active());
    let link = connect(
        &ticket,
        new_secret_key(),
        "Richtig",
        Some(ticket.code.clone()),
    )
    .await
    .unwrap();
    assert!(!s.desktop.pairing_active());
    link.close().await;
    assert_eq!(s.saved.lock().unwrap().len(), 1);
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn parallele_kopplungsversuche_mit_selbem_ticket_lassen_nur_ein_geraet_zu() {
    let s = start_desktop(vec![]).await;
    let ticket = s.desktop.begin_pairing(Duration::from_secs(60)).await;

    let mut handles = Vec::new();
    for i in 0..8 {
        let ticket = ticket.clone();
        handles.push(tokio::spawn(async move {
            let res = connect(
                &ticket,
                new_secret_key(),
                &format!("Handy-{i}"),
                Some(ticket.code.clone()),
            )
            .await;
            if let Ok(link) = res {
                link.close().await;
                true
            } else {
                false
            }
        }));
    }

    let mut ok_count = 0;
    for h in handles {
        if h.await.unwrap() {
            ok_count += 1;
        }
    }
    assert_eq!(ok_count, 1, "genau ein Gerät darf das Einmal-Ticket nutzen");
    assert_eq!(s.saved.lock().unwrap().len(), 1);
    assert!(!s.desktop.pairing_active());
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn parallele_fehlversuche_loesen_rate_limit_aus_ohne_bekannte_geraete_zu_sperren() {
    let known = new_secret_key();
    let s = start_desktop(vec![paired_entry(&known, "Stammhandy")]).await;
    let ticket = bare_ticket(&s.desktop);

    let mut handles = Vec::new();
    for _ in 0..30 {
        let ticket = ticket.clone();
        handles.push(tokio::spawn(async move {
            connect(&ticket, new_secret_key(), "Fremd", None)
                .await
                .err()
        }));
    }

    let mut throttled = 0;
    for h in handles {
        if let Some(LinkError::Rejected(r)) = h.await.unwrap()
            && r.contains("Zu viele")
        {
            throttled += 1;
        }
    }
    assert!(
        throttled > 0,
        "Rate-Limit muss bei parallelen Fehlversuchen greifen"
    );

    // Bekanntes Gerät kommt trotzdem sofort herein.
    let mut link = connect(&ticket, known, "Stammhandy", None).await.unwrap();
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));
    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn schnelles_wiederverbinden_und_mehrfache_verbindungen_ohne_deadlock() {
    let phone_a = new_secret_key();
    let phone_b = new_secret_key();
    let s = start_desktop(vec![
        paired_entry(&phone_a, "Handy-A"),
        paired_entry(&phone_b, "Handy-B"),
    ])
    .await;
    let ticket = bare_ticket(&s.desktop);

    // Schnelles Wiederverbinden nacheinander.
    for _ in 0..10 {
        let mut link = connect(&ticket, phone_a.clone(), "Handy-A", None)
            .await
            .unwrap();
        link.send(ToDesktop::Status).await.unwrap();
        assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));
        link.close().await;
    }

    // Zwei parallele Verbindungen von Handy-A und eine von Handy-B.
    let mut a1 = connect(&ticket, phone_a.clone(), "Handy-A", None)
        .await
        .unwrap();
    let mut a2 = connect(&ticket, phone_a.clone(), "Handy-A", None)
        .await
        .unwrap();
    let mut b1 = connect(&ticket, phone_b, "Handy-B", None).await.unwrap();

    // Ungültige ID beim Entfernen richtet keinen Schaden an.
    s.desktop.revoke("nicht-eine-geraete-id");
    assert_eq!(s.desktop.devices().len(), 2);

    // Entfernen von Handy-A trennt BEIDE Verbindungen von A, nicht aber B.
    s.desktop.revoke(&phone_a.public().to_string());
    assert!(
        tokio::time::timeout(Duration::from_secs(5), a1.recv())
            .await
            .unwrap()
            .is_err()
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(5), a2.recv())
            .await
            .unwrap()
            .is_err()
    );
    b1.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(5), b1.recv())
            .await
            .unwrap()
            .unwrap(),
        ToCompanion::Status(_)
    ));

    b1.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mehr_als_acht_parallele_anfragen_werden_begrenzt_und_blockieren_nicht() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    s.abilities
        .lock()
        .unwrap()
        .insert(Ability::History, Some(true));
    s.slow_delay_ms.store(250, Ordering::Relaxed);

    let mut link = connect(&bare_ticket(&s.desktop), phone, "Pixel", None)
        .await
        .unwrap();
    for id in 1..=12 {
        link.send(ToDesktop::Ask {
            id,
            ask: serde_json::json!({"what": "history", "project": "proj-1"}),
        })
        .await
        .unwrap();
    }

    let mut ok_count = 0;
    let mut busy_count = 0;
    for _ in 0..12 {
        let ToCompanion::Reply { data, error, .. } =
            tokio::time::timeout(Duration::from_secs(10), link.recv())
                .await
                .unwrap()
                .unwrap()
        else {
            panic!("Reply erwartet");
        };
        if data.is_some() && error.is_none() {
            ok_count += 1;
        } else if error.is_some_and(|e| e.contains("Zu viele Anfragen")) {
            busy_count += 1;
        }
    }
    assert_eq!(ok_count, 8);
    assert_eq!(busy_count, 4);

    // Zähler muss wieder frei sein: nächste Anfrage geht durch.
    s.slow_delay_ms.store(0, Ordering::Relaxed);
    link.send(ToDesktop::Ask {
        id: 100,
        ask: serde_json::json!({"what": "history", "project": "proj-1"}),
    })
    .await
    .unwrap();
    let ToCompanion::Reply { id, data, error } = link.recv().await.unwrap() else {
        panic!("Reply erwartet");
    };
    assert_eq!((id, error), (100, None));
    assert!(data.is_some());

    link.close().await;
    s.desktop.shutdown().await;
}

// =============================================================================
// 5. Payload-Grenzen und ungültige Frames
// =============================================================================

#[tokio::test(flavor = "multi_thread")]
async fn antwort_genau_an_und_ueber_der_payload_grenze() {
    let phone = new_secret_key();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    s.abilities
        .lock()
        .unwrap()
        .insert(Ability::History, Some(true));

    let mut link = connect(&bare_ticket(&s.desktop), phone, "Pixel", None)
        .await
        .unwrap();

    // Exakt `MAX_LINE - 1024` Bytes serialisiertes JSON -> erlaubt.
    s.reply_size.store(MAX_LINE - 1024, Ordering::Relaxed);
    link.send(ToDesktop::Ask {
        id: 1,
        ask: serde_json::json!({"what": "history", "project": "proj-1"}),
    })
    .await
    .unwrap();
    let ToCompanion::Reply { id, data, error } = link.recv().await.unwrap() else {
        panic!("Reply erwartet");
    };
    assert_eq!((id, error), (1, None));
    assert_eq!(data.unwrap().as_str().unwrap().len(), MAX_LINE - 1026);

    // Ein Byte darüber -> abgelehnt, Verbindung bleibt offen.
    s.reply_size.store(MAX_LINE - 1023, Ordering::Relaxed);
    link.send(ToDesktop::Ask {
        id: 2,
        ask: serde_json::json!({"what": "history", "project": "proj-1"}),
    })
    .await
    .unwrap();
    let ToCompanion::Reply { id, data, error } = link.recv().await.unwrap() else {
        panic!("Reply erwartet");
    };
    assert_eq!((id, data), (2, None));
    assert!(error.unwrap().contains("zu viel"));

    // Nachfolger-Anfrage funktioniert weiterhin.
    s.reply_size.store(0, Ordering::Relaxed);
    link.send(ToDesktop::Ask {
        id: 3,
        ask: serde_json::json!({"what": "history", "project": "proj-1"}),
    })
    .await
    .unwrap();
    assert!(matches!(
        link.recv().await.unwrap(),
        ToCompanion::Reply {
            id: 3,
            data: Some(_),
            error: None
        }
    ));

    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn rohe_ungueltige_und_uebergrosse_frames_vor_hello_trennen_sauber() {
    let known = new_secret_key();
    let s = start_desktop(vec![paired_entry(&known, "Pixel")]).await;

    let mut oversized_no_nl = vec![b'x'; MAX_LINE + 16];
    let mut oversized_with_nl = vec![b'y'; MAX_LINE + 1];
    oversized_with_nl.push(b'\n');
    let payloads: Vec<Vec<u8>> = vec![
        b"nicht-json\n".to_vec(),
        vec![0xff, 0xfe, b'\n'],
        br#"{"type":"status"}"#.iter().copied().chain(*b"\n").collect(),
        oversized_no_nl.split_off(0),
        oversized_with_nl,
        Vec::new(), // Sofortiges EOF nach Stream-Öffnung
    ];

    for payload in payloads {
        let (ep, conn, mut send, mut recv) =
            open_raw_stream(new_secret_key(), s.desktop.addr()).await;
        if !payload.is_empty() {
            let _ = send.write_all(&payload).await;
        }
        let _ = send.finish();
        assert!(read_line_or_err(&mut recv).await.is_err());
        conn.close(0u32.into(), b"fertig");
        ep.close().await;
    }

    // Desktop bleibt unbeschadet und nimmt bekannte Geräte sofort wieder an.
    let mut link = connect(&bare_ticket(&s.desktop), known, "Pixel", None)
        .await
        .unwrap();
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));
    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn doppeltes_hello_und_kaputter_frame_nach_hello_trennen_nur_diese_verbindung() {
    let known = new_secret_key();
    let s = start_desktop(vec![paired_entry(&known, "Pixel")]).await;

    let bad_after_hello: Vec<Vec<u8>> = vec![
        br#"{"type":"hello","device":"Nochmal"}"#.iter().copied().chain(*b"\n").collect(),
        b"{kaputt\n".to_vec(),
        vec![0xc3, 0x28, b'\n'],
        std::iter::repeat_n(b'z', MAX_LINE).chain(*b"\n").collect(),
    ];

    for payload in bad_after_hello {
        let (ep, conn, mut send, mut recv) = open_raw_stream(known.clone(), s.desktop.addr()).await;
        send_raw_hello(&mut send, &mut recv).await;
        let _ = send.write_all(&payload).await;
        assert!(read_line_or_err(&mut recv).await.is_err());
        conn.close(0u32.into(), b"fertig");
        ep.close().await;
    }

    // Neue reguläre Verbindung funktioniert direkt im Anschluss.
    let mut link = connect(&bare_ticket(&s.desktop), known, "Pixel", None)
        .await
        .unwrap();
    link.send(ToDesktop::Status).await.unwrap();
    assert!(matches!(link.recv().await.unwrap(), ToCompanion::Status(_)));
    link.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test]
async fn gueltige_zeile_genau_an_max_line_wird_akzeptiert_und_eins_darueber_abgelehnt() {
    let known = new_secret_key();
    let s = start_desktop(vec![paired_entry(&known, "Pixel")]).await;

    let base = br#"{"type":"status"}"#;
    let mut exact = vec![b' '; MAX_LINE - base.len() - 1];
    exact.extend_from_slice(base);
    exact.push(b'\n');
    assert_eq!(exact.len(), MAX_LINE);

    let (ep, conn, mut send, mut recv) = open_raw_stream(known.clone(), s.desktop.addr()).await;
    send_raw_hello(&mut send, &mut recv).await;
    send.write_all(&exact).await.unwrap();
    let line = read_line_or_err(&mut recv)
        .await
        .expect("Status an MAX_LINE erwartet");
    let msg: ToCompanion = serde_json::from_str(&line).unwrap();
    assert!(matches!(msg, ToCompanion::Status(_)));

    let mut one_over = vec![b' '; MAX_LINE - base.len()];
    one_over.extend_from_slice(base);
    one_over.push(b'\n');
    assert_eq!(one_over.len(), MAX_LINE + 1);
    let _ = send.write_all(&one_over).await;
    assert!(read_line_or_err(&mut recv).await.is_err());

    conn.close(0u32.into(), b"fertig");
    ep.close().await;
    s.desktop.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn entfernen_waehrend_accept_verhindert_verbindung() {
    let (events, _) = broadcast::channel(16);
    let news = Arc::new(watch::channel(News::default()).0);
    let state = Arc::new(FakeState {
        events,
        answers: Arc::new(Mutex::new(Vec::new())),
        remote_control: Arc::new(AtomicBool::new(false)),
        abilities: Arc::new(Mutex::new(BTreeMap::new())),
        asks: Arc::new(Mutex::new(Vec::new())),
        ask_error: Arc::new(Mutex::new(None)),
        slow_delay_ms: Arc::new(AtomicUsize::new(0)),
        reply_size: Arc::new(AtomicUsize::new(0)),
        paused: Arc::new(Mutex::new(Vec::new())),
        projects: Arc::new(Mutex::new(Vec::new())),
        news,
    });

    let (paired_tx, paired_rx) = std::sync::mpsc::channel::<String>();
    let (revoked_tx, revoked_rx) = std::sync::mpsc::channel::<()>();
    let revoked_rx = Arc::new(Mutex::new(revoked_rx));
    let pause_once = Arc::new(AtomicBool::new(true));

    let desktop = Arc::new(
        DesktopLink::start(
            new_secret_key(),
            "Test-PC".into(),
            Vec::new(),
            move |list| {
                if pause_once.swap(false, Ordering::SeqCst)
                    && let Some(first) = list.first()
                {
                    let _ = paired_tx.send(first.id.clone());
                    let _ = revoked_rx
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(5));
                }
            },
            state,
            Network::LocalOnly,
        )
        .await
        .unwrap(),
    );

    let ticket = desktop.begin_pairing(Duration::from_secs(60)).await;
    let revoker_desktop = Arc::clone(&desktop);
    let revoker = std::thread::spawn(move || {
        let id = paired_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("on_change nach Kopplung erwartet");
        revoker_desktop.revoke(&id);
        let _ = revoked_tx.send(());
    });

    let phone = new_secret_key();
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        connect(&ticket, phone, "Handy", Some(ticket.code.clone())),
    )
    .await
    .expect("kein Deadlock zwischen admit/on_change und revoke");

    revoker.join().unwrap();
    assert!(
        desktop.devices().is_empty(),
        "entferntes Gerät darf nicht in der Liste stehen"
    );
    assert!(
        result.is_err(),
        "ein während accept entferntes Gerät darf keine Verbindung bekommen"
    );

    desktop.shutdown_ref().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paralleles_entfernen_und_verbinden_ohne_deadlock() {
    let phone = new_secret_key();
    let id = phone.public().to_string();
    let s = start_desktop(vec![paired_entry(&phone, "Pixel")]).await;
    let desktop = Arc::new(s.desktop);
    let ticket = bare_ticket(&desktop);

    let revoker_desktop = Arc::clone(&desktop);
    let revoker_id = id.clone();
    let revoker = tokio::spawn(async move {
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(2)).await;
            revoker_desktop.revoke(&revoker_id);
        }
    });

    let connector = tokio::spawn(async move {
        for _ in 0..5 {
            if let Ok(mut link) = connect(&ticket, phone.clone(), "Pixel", None).await {
                let _ = link.send(ToDesktop::Status).await;
                let _ = tokio::time::timeout(Duration::from_millis(200), link.recv()).await;
                link.close().await;
            }
        }
    });

    tokio::time::timeout(Duration::from_secs(10), async {
        revoker.await.unwrap();
        connector.await.unwrap();
    })
    .await
    .expect("kein Deadlock bei parallelem revoke und connect");

    assert!(desktop.devices().is_empty());
    let after = tokio::time::timeout(
        Duration::from_secs(5),
        connect(&bare_ticket(&desktop), new_secret_key(), "Fremd", None),
    )
    .await
    .unwrap();
    assert!(after.is_err());

    desktop.shutdown_ref().await;
}
