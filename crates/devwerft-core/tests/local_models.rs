//! Lokales Modell in einem Schritt (ADR-0068), gegen ein nachgebautes Ollama.

#[path = "common/model_server.rs"]
mod model_server;
#[path = "common/ollama_server.rs"]
mod ollama_server;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::forge::{ForgeError, SecretStore, UreqClient};
use devwerft_core::harness::HarnessKind;
use devwerft_core::models::local::{
    Config, Gpu, Hardware, LocalError, LocalModel, LocalModels, Outcome, Package, Phase, Places,
    SetupEvent, SetupRequest, VERSION,
};
use devwerft_core::models::{ApiKind, Grade, ModelStore, ServerKind};
use model_server::{Behavior, ModelServer, Tools};
use ollama_server::{OllamaServer, State};
use sha2::{Digest, Sha256};

const DEAD: &str = "http://127.0.0.1:9";

#[derive(Default)]
struct Secrets(RefCell<HashMap<String, String>>);

impl SecretStore for Secrets {
    fn get(&self, key: &str) -> Result<Option<String>, ForgeError> {
        Ok(self.0.borrow().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), ForgeError> {
        self.0.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), ForgeError> {
        self.0.borrow_mut().remove(key);
        Ok(())
    }
}

/// Eine Laufzeit, die nur aus dem Dateinamen besteht. Auf dem Anschluss
/// antwortet schon das nachgebaute Ollama.
fn archive() -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::none());
    let mut tar = tar::Builder::new(gz);
    let content = vec![7; 300_000];
    let mut header = tar::Header::new_gnu();
    header.set_size(content.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, "ollama", &content[..])
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

struct Bench {
    dir: tempfile::TempDir,
    server: OllamaServer,
    config: Option<Config>,
    secrets: Secrets,
    stop: Arc<AtomicBool>,
    events: RefCell<Vec<SetupEvent>>,
}

/// `system`: Das nachgebaute Ollama gehört dem Nutzer, sonst ist es das eigene.
fn bench(system: bool, behavior: Behavior) -> Bench {
    let chat = ModelServer::start(behavior);
    let archive = archive();
    let sha256 = Sha256::digest(&archive)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let size = archive.len() as u64;
    let server = OllamaServer::start(
        &chat.address,
        State {
            version: VERSION.into(),
            size: 1000,
            archive,
            ..State::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::new(dir.path().join("lokal"));
    config.port = if system { 9 } else { server.port };
    config.places = Places {
        ollama: if system {
            server.address.clone()
        } else {
            DEAD.into()
        },
        lm_studio: DEAD.into(),
        llama_cpp: DEAD.into(),
        registry: server.address.clone(),
    };
    config.package = Some(Package {
        url: format!("{}/laufzeit.tgz", server.address),
        sha256,
        size,
        unpacked: 400_000,
    });
    config.catalog = vec![LocalModel {
        id: "winzig".into(),
        name: "Winzig".into(),
        maker: "Test".into(),
        tag: "winzig:1b".into(),
        size: 1000,
        context_memory: 1000,
        license: "MIT".into(),
        license_url: "https://example.org".into(),
        policy_url: None,
    }];
    config.machine = Some((
        Hardware {
            ram: 16 << 30,
            gpus: vec![Gpu {
                name: "Testkarte".into(),
                memory: 8 << 30,
            }],
            shared_memory: false,
        },
        100_000_000_000,
    ));
    Bench {
        dir,
        server,
        config: Some(config),
        secrets: Secrets::default(),
        stop: Arc::default(),
        events: RefCell::default(),
    }
}

impl Bench {
    fn change(mut self, change: impl FnOnce(&mut Config)) -> Self {
        change(self.config.as_mut().unwrap());
        self
    }

    fn models(&mut self) -> LocalModels {
        LocalModels::new(self.config.take().unwrap())
    }

    fn store(&self) -> ModelStore<'_, Secrets> {
        ModelStore::new(&self.dir.path().join("models.json"), &self.secrets)
    }

    fn setup(&self, models: &LocalModels, harness: HarnessKind) -> Result<Outcome, LocalError> {
        self.request(models, harness, false)
    }

    fn request(
        &self,
        models: &LocalModels,
        harness: HarnessKind,
        accept_slow: bool,
    ) -> Result<Outcome, LocalError> {
        models.setup(
            &SetupRequest {
                model: "winzig".into(),
                harness,
                accept_slow,
            },
            &self.store(),
            &UreqClient::default(),
            &self.stop,
            &mut |event| self.events.borrow_mut().push(event),
        )
    }

    fn phases(&self) -> Vec<Phase> {
        self.events
            .borrow()
            .iter()
            .filter_map(|e| match e {
                SetupEvent::Phase { phase } => Some(*phase),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn ein_schritt_vom_leeren_rechner_bis_zum_agenten() {
    let mut bench = bench(false, Behavior::default());
    let models = bench.models();
    let before = models.overview();
    assert_eq!(before.recommended.as_deref(), Some("winzig"));
    assert!(before.offers[0].download > 300_000, "mit Laufzeit");
    assert!(before.servers.is_empty());

    let done = bench.setup(&models, HarnessKind::Claude).unwrap();
    assert_eq!(done.grade, Grade::Good);
    assert!(done.assigned);
    assert_eq!(done.profile.api, ApiKind::Anthropic);
    assert_eq!(done.profile.base_url, bench.server.address);
    assert_eq!(done.profile.model, "devwerft-winzig:128k");
    assert_eq!(
        bench.phases(),
        [
            Phase::Engine,
            Phase::Unpack,
            Phase::Start,
            Phase::Model,
            Phase::Check
        ]
    );
    let created = bench.server.state.lock().unwrap().created[0].clone();
    assert_eq!(created["from"], "winzig:1b");
    assert_eq!(created["parameters"]["num_ctx"], 131_072);
    // Fortschritt über alle Teile des Modells.
    assert!(bench.events.borrow().contains(&SetupEvent::Bytes {
        done: 100,
        total: 1000
    }));

    let settings = bench.store().load().unwrap();
    assert_eq!(settings.use_for[&HarnessKind::Claude], done.profile.id);
    assert!(settings.profiles[0].check.is_some());
    let after = models.overview();
    assert!(after.offers[0].installed);
    assert_eq!(after.offers[0].download, 0);
}

#[test]
fn zweiter_agent_laedt_nichts_noch_einmal() {
    let mut bench = bench(false, Behavior::default());
    let models = bench.models();
    bench.setup(&models, HarnessKind::Claude).unwrap();
    bench.setup(&models, HarnessKind::Codex).unwrap();
    // OpenCode nimmt dasselbe Profil wie Codex, ohne neue Probe.
    bench.events.borrow_mut().clear();
    bench.setup(&models, HarnessKind::OpenCode).unwrap();
    assert_eq!(bench.phases(), [Phase::Start]);
    assert_eq!(bench.server.calls("/api/pull"), 1);
    assert_eq!(bench.server.calls("/laufzeit.tgz"), 1);
    let settings = bench.store().load().unwrap();
    assert_eq!(settings.profiles.len(), 2);
    assert_eq!(settings.use_for.len(), 3);
}

#[test]
fn abgebrochener_download_geht_weiter_und_wird_geprueft() {
    let mut bench = bench(false, Behavior::default());
    bench.server.state.lock().unwrap().cut = Some(120_000);
    let models = bench.models();
    bench.setup(&models, HarnessKind::Codex).unwrap();
    let state = bench.server.state.lock().unwrap();
    let loads: Vec<_> = state
        .calls
        .iter()
        .filter(|c| c.contains("laufzeit"))
        .collect();
    assert_eq!(loads.len(), 2, "{loads:?}");
    assert!(loads[0].ends_with("ab 0"));
    assert!(!loads[1].ends_with("ab 0"), "setzt fort: {loads:?}");
}

#[test]
fn falsche_pruefsumme_laesst_nichts_liegen() {
    let mut bench = bench(false, Behavior::default())
        .change(|c| c.package.as_mut().unwrap().sha256 = "0".repeat(64));
    let models = bench.models();
    assert_eq!(
        bench.setup(&models, HarnessKind::Codex),
        Err(LocalError::Checksum)
    );
    assert!(!bench.dir.path().join("lokal/laufzeit.tgz").exists());
    assert_eq!(bench.server.calls("/api/pull"), 0);
    assert!(bench.store().load().unwrap().profiles.is_empty());
}

#[test]
fn anhalten_wirkt_mitten_im_download() {
    let mut bench = bench(false, Behavior::default());
    bench.server.state.lock().unwrap().stall = true;
    let models = bench.models();
    let stop = Arc::clone(&bench.stop);
    let state = Arc::clone(&bench.server.state);
    // Erst anhalten, wenn der Download läuft: Unter Windows dauert schon der
    // Blick auf einen Anschluss, an dem niemand antwortet, rund zwei Sekunden.
    let stopping = std::thread::spawn(move || {
        let limit = Instant::now() + Duration::from_secs(60);
        let loading = || {
            let calls = &state.lock().unwrap().calls;
            calls.iter().any(|call| call.contains("/laufzeit.tgz"))
        };
        while !loading() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(500));
        stop.store(true, Ordering::Relaxed);
        Instant::now()
    });
    assert_eq!(
        bench.setup(&models, HarnessKind::Codex),
        Err(LocalError::Stopped)
    );
    assert!(stopping.join().unwrap().elapsed() < Duration::from_secs(5));
    // Das Angefangene bleibt für das nächste Mal, bis der Nutzer es wegräumt.
    assert!(bench.dir.path().join("lokal/laufzeit.tgz").exists());
    models.discard().unwrap();
    assert_eq!(models.overview().used_space, 0);
}

#[test]
fn ungeeigneter_rechner_laedt_nichts() {
    let machine = |vram: u64, ram: u64, free: u64| {
        move |c: &mut Config| {
            c.machine = Some((
                Hardware {
                    ram: ram << 30,
                    gpus: vec![Gpu {
                        name: "Klein".into(),
                        memory: vram << 30,
                    }],
                    shared_memory: false,
                },
                free,
            ));
        }
    };
    let plenty = 100_000_000_000;
    for (change, expected) in [
        (machine(1, 0, plenty), LocalError::TooBig),
        (machine(1, 8, plenty), LocalError::Slow),
    ] {
        let mut bench = bench(false, Behavior::default()).change(change);
        let models = bench.models();
        assert_eq!(models.overview().recommended, None);
        assert_eq!(bench.setup(&models, HarnessKind::Codex), Err(expected));
        assert!(bench.events.borrow().is_empty());
        assert_eq!(bench.server.calls("/"), 0);
    }

    let mut full = bench(false, Behavior::default()).change(machine(8, 16, 1_000_000_000));
    let models = full.models();
    assert_eq!(models.overview().recommended, None);
    assert!(matches!(
        full.setup(&models, HarnessKind::Codex),
        Err(LocalError::NoSpace(missing)) if missing > 4_000_000_000
    ));

    // Wer es trotzdem will, muss es ausdrücklich sagen.
    let mut slow = bench(false, Behavior::default()).change(machine(1, 8, plenty));
    let models = slow.models();
    assert!(slow.request(&models, HarnessKind::Codex, true).is_ok());
}

#[test]
fn groesser_als_angekuendigt_wird_nicht_geladen() {
    let mut bench = bench(false, Behavior::default());
    bench.server.state.lock().unwrap().size = 5000;
    let models = bench.models();
    assert_eq!(
        bench.setup(&models, HarnessKind::Codex),
        Err(LocalError::Changed(5000))
    );
    assert_eq!(bench.server.calls("/laufzeit.tgz"), 0);
}

#[test]
fn schlechte_probe_wird_nicht_zugeordnet() {
    let mut bench = bench(
        false,
        Behavior {
            tools: Tools::DoubledName,
            ..Behavior::default()
        },
    );
    let models = bench.models();
    let done = bench.setup(&models, HarnessKind::Codex).unwrap();
    assert_eq!((done.grade, done.assigned), (Grade::Bad, false));
    let settings = bench.store().load().unwrap();
    assert_eq!(settings.profiles.len(), 1);
    assert!(settings.use_for.is_empty());
}

#[test]
fn fehler_von_ollama_kommt_an() {
    let mut bench = bench(false, Behavior::default());
    bench.server.state.lock().unwrap().pull_error = Some("max retries exceeded".into());
    let models = bench.models();
    assert_eq!(
        bench.setup(&models, HarnessKind::Codex),
        Err(LocalError::Ollama("max retries exceeded".into()))
    );
    // Der zweite Anlauf führt zum Ziel.
    assert!(bench.setup(&models, HarnessKind::Codex).is_ok());
}

#[test]
fn vorhandenes_ollama_wird_genutzt_und_bleibt_heil() {
    let mut bench = bench(true, Behavior::default());
    bench.server.state.lock().unwrap().models = vec!["winzig:1b".into(), "meins:latest".into()];
    let models = bench.models();
    let overview = models.overview();
    assert_eq!(overview.uses.as_deref(), Some(&*bench.server.address));
    assert_eq!(overview.servers[0].server, ServerKind::Ollama);
    assert_eq!(overview.offers[0].download, 0);

    bench.setup(&models, HarnessKind::Codex).unwrap();
    assert_eq!(bench.phases(), [Phase::Check]);
    assert_eq!(bench.server.calls("/laufzeit.tgz"), 0);

    models.remove("winzig", &bench.store()).unwrap();
    // Was der Nutzer vorher hatte, ist noch da.
    assert_eq!(
        bench.server.state.lock().unwrap().models,
        ["winzig:1b", "meins:latest"]
    );
    let settings = bench.store().load().unwrap();
    assert!(settings.profiles.is_empty() && settings.use_for.is_empty());
}

#[test]
fn altes_ollama_bleibt_unberuehrt() {
    let mut bench = bench(true, Behavior::default());
    bench.server.state.lock().unwrap().version = "0.9.1".into();
    let models = bench.models();
    let overview = models.overview();
    assert_eq!(overview.uses, None);
    assert!(overview.offers[0].download > 300_000);
}

#[test]
fn entfernen_gibt_den_platz_frei() {
    let mut bench = bench(false, Behavior::default());
    let models = bench.models();
    bench.setup(&models, HarnessKind::Codex).unwrap();
    assert!(models.overview().used_space > 0);
    models.remove("winzig", &bench.store()).unwrap();
    let after = models.overview();
    assert!(!after.offers[0].installed);
    assert!(!bench.dir.path().join("lokal/ollama").exists());
    assert!(bench.store().load().unwrap().profiles.is_empty());
    assert_eq!(
        models.remove("winzig", &bench.store()),
        Err(LocalError::UnknownModel)
    );
}

#[test]
fn startet_nur_die_eigene_laufzeit() {
    // Auf dem Anschluss antwortet niemand, und das Programm ist keins.
    let mut bench = bench(false, Behavior::default()).change(|c| c.port = 9);
    let models = bench.models();
    models
        .wake("http://127.0.0.1:11434/v1", &bench.stop)
        .unwrap();
    models
        .wake("https://models.example.org/v1", &bench.stop)
        .unwrap();
    assert!(matches!(
        models.wake("http://127.0.0.1:9/v1", &bench.stop),
        Err(LocalError::Start(_))
    ));
    assert!(matches!(
        bench.setup(&models, HarnessKind::Codex),
        Err(LocalError::Start(_))
    ));
}

#[test]
fn agent_ohne_eigene_modelle_wird_abgelehnt() {
    let mut bench = bench(false, Behavior::default());
    let models = bench.models();
    assert!(matches!(
        bench.setup(&models, HarnessKind::Gemini),
        Err(LocalError::Model(_))
    ));
    assert_eq!(bench.server.calls("/"), 0);
}

#[test]
fn discard_verweigert_loeschung_bei_beschaedigter_zustandsdatei() {
    let mut bench = bench(false, Behavior::default());
    let root = bench.dir.path().join("lokal");
    let models = bench.models();
    bench.setup(&models, HarnessKind::Codex).unwrap();
    let list = root.join("eingerichtet.json");
    std::fs::write(&list, "{kaputt").unwrap();

    let err = models.discard().unwrap_err();
    assert!(matches!(err, LocalError::Io(_)), "{err:?}");
    // Auch ein zweiter Versuch darf nichts löschen; die kaputte Datei bleibt liegen.
    let err_again = models.discard().unwrap_err();
    assert!(matches!(err_again, LocalError::Io(_)), "{err_again:?}");
    assert!(root.join("ollama").exists());
    assert!(list.exists());
    // Die Übersicht legt die kaputte Datei erst beim normalen Lesen beiseite.
    assert!(models.overview().offers.iter().all(|o| !o.installed));
    assert!(root.join("beschaedigt").exists());
}

#[test]
fn net_begrenzt_download_groesse_content_range_und_zeilenlaenge() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    let spawn_server = |reply: &'static [u8]| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                    if line.is_empty() {
                        break;
                    }
                }
                let _ = stream.write_all(reply);
            }
        });
        addr
    };

    let dir = tempfile::tempdir().unwrap();
    let net = devwerft_core::models::local::Net {
        stop: Arc::default(),
    };

    // Zu große 200-Antwort wird abgebrochen und die Teildatei entfernt.
    let big_url = spawn_server(
        b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n01234567890123456789",
    );
    let big_target = dir.path().join("big.part");
    assert_eq!(
        net.download(&big_url, &big_target, 10, "egal", &mut |_| {}),
        Err(LocalError::Checksum)
    );
    assert!(!big_target.exists());

    // Falsche Content-Range bei 206 wird sofort abgelehnt, ohne weiterzuschreiben.
    let bad_range_url = spawn_server(
        b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-9/10\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789",
    );
    let range_target = dir.path().join("range.part");
    std::fs::write(&range_target, b"01234").unwrap();
    let err = net
        .download(&bad_range_url, &range_target, 10, "egal", &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, LocalError::Network(_)), "{err:?}");
    assert_eq!(std::fs::read(&range_target).unwrap(), b"01234");

    // Überlange Zeile in Net::order bricht sauber ab.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let line_url = format!("http://{}/api/pull", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        if let Some(mut stream) = listener.incoming().flatten().next() {
            for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                if line.is_empty() {
                    break;
                }
            }
            let body = vec![b'x'; 1024 * 1024 + 32];
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    let err = net
        .order("POST", &line_url, &serde_json::json!({}), &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, LocalError::Network(_)), "{err:?}");
}
