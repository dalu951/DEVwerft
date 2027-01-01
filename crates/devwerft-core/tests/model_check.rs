//! Probe für eigene Modelle (ADR-0057) gegen einen nachgebauten Server.

#[path = "common/model_server.rs"]
mod model_server;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::forge::UreqClient;
use devwerft_core::models::{
    ApiKind, CheckEvent, Finding, Grade, ModelCheck, ModelError, ServerKind, StepKind, check,
    sees_images,
};
use model_server::{Behavior, Images, ModelServer, Tools};
use serde_json::json;

fn run(server: &ModelServer, api: ApiKind) -> Result<ModelCheck, ModelError> {
    let base = match api {
        ApiKind::OpenAi => format!("{}/v1", server.address),
        ApiKind::Anthropic => server.address.clone(),
    };
    check(
        &UreqClient::default(),
        api,
        &base,
        "lokal",
        "test-modell",
        Arc::default(),
        &mut |_| {},
    )
}

fn finding(check: &ModelCheck, kind: StepKind) -> (Grade, Finding) {
    let step = check.steps.iter().find(|s| s.kind == kind).unwrap();
    (step.grade, step.finding)
}

#[test]
fn tauglicher_server_besteht_alle_vier_proben() {
    for api in [ApiKind::OpenAi, ApiKind::Anthropic] {
        let result = run(&ModelServer::start(Behavior::default()), api).unwrap();
        assert_eq!(result.steps.len(), 4);
        assert_eq!(result.grade(), Grade::Good, "{api:?}: {:?}", result.steps);
        assert_eq!(result.context, 64_000);
        assert_eq!(result.limits().unwrap().context, 64_000);
    }
}

#[test]
fn server_mit_4k_wird_erkannt() {
    for api in [ApiKind::OpenAi, ApiKind::Anthropic] {
        for reject in [false, true] {
            let server = ModelServer::start(Behavior {
                context: 4096,
                reject,
                ..Behavior::default()
            });
            let result = run(&server, api).unwrap();
            assert_eq!(
                finding(&result, StepKind::Context),
                (Grade::Bad, Finding::ContextSmall),
                "{api:?}, lehnt ab: {reject}"
            );
            assert_eq!(result.context, 4_000);
            assert_eq!(result.limits(), None);
        }
    }
}

#[test]
fn auskunft_des_servers_spart_versuche_und_nennt_das_programm() {
    let server = ModelServer::start(Behavior {
        context: 40_960,
        facts: Some((
            "/api/ps",
            json!({ "models": [{ "name": "test-modell:latest", "context_length": 40_960 }] }),
        )),
        ..Behavior::default()
    });
    let result = run(&server, ApiKind::OpenAi).unwrap();
    assert_eq!(result.server, ServerKind::Ollama);
    assert_eq!((result.context, result.declared), (40_960, Some(40_960)));
    assert_eq!(
        finding(&result, StepKind::Context),
        (Grade::Weak, Finding::ContextTight)
    );
    let asked = server.requests.lock().unwrap();
    let long = asked.iter().filter(|r| r["tools"].is_null()).count();
    assert_eq!(long, 2, "erste Frage und ein einziger langer Text");
}

#[test]
fn falsche_auskunft_ersetzt_die_probe_nicht() {
    let server = ModelServer::start(Behavior {
        context: 8_192,
        facts: Some((
            "/props",
            json!({ "default_generation_settings": { "n_ctx": 131_072 } }),
        )),
        ..Behavior::default()
    });
    let result = run(&server, ApiKind::OpenAi).unwrap();
    assert_eq!(result.server, ServerKind::LlamaCpp);
    assert_eq!(result.context, 8_000);
}

#[test]
fn grosser_kontext_ohne_auskunft_wird_nachgemessen() {
    let server = ModelServer::start(Behavior {
        context: 1_000_000,
        ..Behavior::default()
    });
    assert_eq!(run(&server, ApiKind::OpenAi).unwrap().context, 128_000);
}

#[test]
fn schwaechen_bei_werkzeugen_werden_benannt() {
    for (tools, expected) in [
        (Tools::DoubledName, (Grade::Bad, Finding::ToolNameWrong)),
        (Tools::AsText, (Grade::Bad, Finding::ToolAsText)),
        (Tools::Ignored, (Grade::Bad, Finding::ToolIgnored)),
        (Tools::Rejected, (Grade::Bad, Finding::ToolsRejected)),
        (
            Tools::BadArguments,
            (Grade::Bad, Finding::ToolArgumentsWrong),
        ),
        (Tools::Endless, (Grade::Bad, Finding::ToolEndless)),
        (Tools::GivesUp, (Grade::Weak, Finding::ToolGaveUp)),
    ] {
        let server = ModelServer::start(Behavior {
            tools,
            ..Behavior::default()
        });
        let result = run(&server, ApiKind::OpenAi).unwrap();
        assert_eq!(finding(&result, StepKind::Tools), expected, "{tools:?}");
    }
}

#[test]
fn antwort_am_stueck_faellt_auf() {
    let server = ModelServer::start(Behavior {
        stream: false,
        ..Behavior::default()
    });
    for api in [ApiKind::OpenAi, ApiKind::Anthropic] {
        let result = run(&server, api).unwrap();
        assert_eq!(
            finding(&result, StepKind::Streaming),
            (Grade::Bad, Finding::NotStreamed)
        );
        assert_eq!(finding(&result, StepKind::Tools).0, Grade::Good);
    }
}

#[test]
fn anhalten_wirkt_mitten_im_warten() {
    let server = ModelServer::start(Behavior {
        delay: Duration::from_secs(30),
        ..Behavior::default()
    });
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        flag.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let mut events = Vec::new();
    let result = check(
        &UreqClient::default(),
        ApiKind::OpenAi,
        &format!("{}/v1", server.address),
        "lokal",
        "test-modell",
        stop,
        &mut |event| events.push(event),
    );
    assert_eq!(result, Err(ModelError::Stopped));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        events,
        [CheckEvent::Started {
            kind: StepKind::Streaming
        }]
    );
}

#[test]
fn nicht_erreichbarer_server_ist_ein_fehler() {
    let result = check(
        &UreqClient::default(),
        ApiKind::OpenAi,
        "http://127.0.0.1:9/v1",
        "lokal",
        "test-modell",
        Arc::default(),
        &mut |_| {},
    );
    assert!(matches!(result, Err(ModelError::Network(_))));
}

#[test]
fn gesendet_wird_nur_beispieltext() {
    let server = ModelServer::start(Behavior::default());
    run(&server, ApiKind::OpenAi).unwrap();
    let here = std::env::current_dir().unwrap().display().to_string();
    for request in server.requests.lock().unwrap().iter() {
        assert!(!request.to_string().contains(&here));
        assert_eq!(request["model"], "test-modell");
    }
}

fn images(server: &ModelServer, api: ApiKind) -> Result<Option<bool>, ModelError> {
    let base = match api {
        ApiKind::OpenAi => format!("{}/v1", server.address),
        ApiKind::Anthropic => server.address.clone(),
    };
    sees_images(api, &base, "lokal", "test-modell", Arc::default())
}

#[test]
fn bilder_zaehlen_nur_wenn_das_modell_die_zahl_liest() {
    for api in [ApiKind::OpenAi, ApiKind::Anthropic] {
        for (behavior, expected) in [
            (Images::Seen, true),
            (Images::Dropped, false),
            (Images::Rejected, false),
        ] {
            let server = ModelServer::start(Behavior {
                images: behavior,
                ..Behavior::default()
            });
            assert_eq!(images(&server, api), Ok(Some(expected)), "{behavior:?}");
            let sent = server.requests.lock().unwrap()[0]["messages"][0]["content"].clone();
            assert_eq!(sent.as_array().unwrap().len(), 2);
        }
    }
}

#[test]
fn ohne_antwort_bleibt_die_bildfrage_offen() {
    let server = ModelServer::start(Behavior {
        images: Images::Rejected,
        context: 0,
        reject: true,
        ..Behavior::default()
    });
    assert_eq!(images(&server, ApiKind::OpenAi), Ok(None));
}

#[test]
fn modellpruefung_folgt_keiner_weiterleitung_mit_api_key() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    let hits = Arc::new(AtomicUsize::new(0));
    let target_hits = Arc::clone(&hits);
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let target_addr = target.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in target.incoming().flatten() {
            target_hits.fetch_add(1, Ordering::Relaxed);
            let mut stream = stream;
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
        }
    });

    let source = TcpListener::bind("127.0.0.1:0").unwrap();
    let source_addr = source.local_addr().unwrap();
    let location = format!("http://{target_addr}/collect");
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = source.accept() {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let result = check(
        &UreqClient::default(),
        ApiKind::Anthropic,
        &format!("http://{source_addr}"),
        "sk-geheim-test",
        "test-modell",
        Arc::default(),
        &mut |_| {},
    );
    assert!(matches!(result, Err(ModelError::Http(302))), "{result:?}");
    assert_eq!(hits.load(Ordering::Relaxed), 0);
}
