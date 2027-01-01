//! Modell-Backends: Profile speichern, Harness zuordnen, Verbindung prüfen.

mod common;

use std::cell::RefCell;
use std::collections::HashMap;

use common::FakeHttp;
use devwerft_core::forge::{ForgeError, Method, SecretStore};
use devwerft_core::harness::HarnessKind;
use devwerft_core::models::{
    ApiKind, HarnessEnv, ModelCheck, ModelError, ModelStore, NewProfile, probe, usage,
};

#[derive(Default)]
struct MemorySecrets(RefCell<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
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

fn form(name: &str, api: ApiKind) -> NewProfile {
    NewProfile {
        id: None,
        name: name.into(),
        api,
        base_url: "https://models.example.org/v1".into(),
        model: "qwen3-coder".into(),
        subscription: true,
    }
}

#[test]
fn profil_speichern_schluessel_nur_im_schluesselbund() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("models.json");
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&file, &secrets);

    let profile = store
        .save_profile(&form("Xeon", ApiKind::OpenAi), Some(" sk-geheim "))
        .unwrap();

    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("sk-geheim"));
    assert_eq!(store.key(&profile).unwrap(), "sk-geheim");
    assert_eq!(store.load().unwrap().profiles, vec![profile]);
}

#[test]
fn neues_profil_braucht_schluessel_bearbeiten_nicht() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);

    assert!(matches!(
        store.save_profile(&form("Xeon", ApiKind::OpenAi), None),
        Err(ModelError::Invalid(_))
    ));
    let saved = store
        .save_profile(&form("Xeon", ApiKind::OpenAi), Some("k1"))
        .unwrap();
    let mut edit = form("Xeon neu", ApiKind::OpenAi);
    edit.id = Some(saved.id.clone());
    let edited = store.save_profile(&edit, Some("")).unwrap();
    assert_eq!(edited.id, saved.id);
    assert_eq!(store.key(&edited).unwrap(), "k1");
    assert_eq!(store.load().unwrap().profiles.len(), 1);
}

#[test]
fn modell_im_eigenen_netz_geht_ohne_schluessel() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);
    let mut local = form("Ollama", ApiKind::OpenAi);
    local.base_url = "http://192.168.1.20:11434/v1".into();

    let saved = store.save_profile(&local, None).unwrap();
    assert_eq!(store.key(&saved).unwrap(), "lokal");

    // Ein später gesetzter Schlüssel bleibt beim Bearbeiten erhalten.
    local.id = Some(saved.id);
    store.save_profile(&local, Some("echt")).unwrap();
    let edited = store.save_profile(&local, None).unwrap();
    assert_eq!(store.key(&edited).unwrap(), "echt");
}

#[test]
fn harness_nutzt_zugeordnetes_profil() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);
    let qwen = store
        .save_profile(&form("Xeon", ApiKind::OpenAi), Some("sk-q"))
        .unwrap();

    let used = || {
        store
            .load()
            .unwrap()
            .use_for
            .get(&HarnessKind::Qwen)
            .cloned()
    };
    assert_eq!(used(), None);
    store.use_for(HarnessKind::Qwen, Some(&qwen.id)).unwrap();
    let env = store
        .profile_env(HarnessKind::Qwen, &used().unwrap())
        .unwrap();
    assert_eq!(env.model.as_deref(), Some(qwen.model.as_str()));
    assert_eq!(env.get("OPENAI_API_KEY"), Some("sk-q"));

    // Claude Code kann kein OpenAI-Profil nutzen.
    assert!(matches!(
        store.use_for(HarnessKind::Claude, Some(&qwen.id)),
        Err(ModelError::Incompatible { .. })
    ));

    store.use_for(HarnessKind::Qwen, None).unwrap();
    assert_eq!(used(), None);
}

#[test]
fn entfernen_loest_zuordnung_und_loescht_schluessel() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);
    let p = store
        .save_profile(&form("Gateway", ApiKind::Anthropic), Some("k"))
        .unwrap();
    store.use_for(HarnessKind::Claude, Some(&p.id)).unwrap();

    store.remove(&p.id).unwrap();
    let settings = store.load().unwrap();
    assert!(settings.profiles.is_empty());
    assert!(settings.use_for.is_empty());
    assert!(secrets.0.borrow().is_empty());
}

#[test]
fn api_wechsel_loest_unpassende_zuordnung() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);
    let p = store
        .save_profile(&form("Xeon", ApiKind::OpenAi), Some("k"))
        .unwrap();
    store.use_for(HarnessKind::Qwen, Some(&p.id)).unwrap();

    let mut edit = form("Xeon", ApiKind::Anthropic);
    edit.id = Some(p.id.clone());
    store.save_profile(&edit, None).unwrap();
    assert!(store.load().unwrap().use_for.is_empty());
}

#[test]
fn verbindungstest_openai_liest_modellliste() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"object":"list","data":[{"id":"qwen3-coder"},{"id":"qwen3-32b"}]}"#,
    )]);
    let result = probe(&http, ApiKind::OpenAi, "https://m.example.org/v1/", "sk-1").unwrap();
    assert_eq!(result.models, vec!["qwen3-32b", "qwen3-coder"]);

    let request = http.request(0);
    assert_eq!(request.method, Method::Get);
    assert_eq!(request.url, "https://m.example.org/v1/models");
    assert!(request.body.is_none());
    assert!(
        request
            .headers
            .contains(&("Authorization".into(), "Bearer sk-1".into()))
    );
}

#[test]
fn verbindungstest_anthropic_nutzt_v1_und_api_key_header() {
    let http = FakeHttp::with(vec![(200, r#"{"data":[{"id":"qwen3-coder"}]}"#)]);
    probe(&http, ApiKind::Anthropic, "https://gw.example.org", "k").unwrap();
    let request = http.request(0);
    assert_eq!(request.url, "https://gw.example.org/v1/models");
    assert!(request.headers.contains(&("x-api-key".into(), "k".into())));
    assert!(
        request
            .headers
            .iter()
            .any(|(k, _)| k == "anthropic-version")
    );
}

#[test]
fn verbindungstest_meldet_verstaendliche_fehler() {
    for (status, expected) in [
        (401, ModelError::KeyRejected),
        (403, ModelError::KeyRejected),
        (404, ModelError::NoModelList),
        (429, ModelError::RateLimited),
        (502, ModelError::Http(502)),
    ] {
        let http = FakeHttp::with(vec![(status, "")]);
        assert_eq!(
            probe(&http, ApiKind::OpenAi, "https://m.example.org/v1", "k"),
            Err(expected)
        );
    }
    let http = FakeHttp::with(vec![(200, "<html>")]);
    assert!(matches!(
        probe(&http, ApiKind::OpenAi, "https://m.example.org/v1", "k"),
        Err(ModelError::InvalidResponse(_))
    ));
    let http = FakeHttp::with(vec![]);
    assert!(matches!(
        probe(&http, ApiKind::OpenAi, "https://m.example.org/v1", "k"),
        Err(ModelError::Network(_))
    ));
    let http = FakeHttp::with(vec![]);
    assert_eq!(
        probe(&http, ApiKind::OpenAi, "http://m.example.org/v1", "k"),
        Err(ModelError::InsecureUrl)
    );
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn verbrauch_vom_abo_server() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"plan":"Pro","period_end":"2026-12-31","tokens_used":1200,"tokens_included":5000000}"#,
    )]);
    let u = usage(&http, ApiKind::OpenAi, "https://m.example.org/v1", "k")
        .unwrap()
        .unwrap();
    assert_eq!(u.tokens_used, 1200);
    assert_eq!(u.tokens_included, Some(5_000_000));
    assert_eq!(
        http.request(0).url,
        "https://m.example.org/v1/devwerft/usage"
    );

    let http = FakeHttp::with(vec![(404, "")]);
    assert_eq!(
        usage(&http, ApiKind::OpenAi, "https://m.example.org/v1", "k").unwrap(),
        None
    );
    let http = FakeHttp::with(vec![(401, "")]);
    assert_eq!(
        usage(&http, ApiKind::OpenAi, "https://m.example.org/v1", "k"),
        Err(ModelError::KeyRejected)
    );
}

#[test]
fn probe_gilt_bis_sich_das_modell_aendert() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);
    let saved = store
        .save_profile(&form("Xeon", ApiKind::OpenAi), Some("k"))
        .unwrap();
    let result = ModelCheck {
        checked_at: "2026-12-23T12:00:00Z".into(),
        server: Default::default(),
        steps: vec![],
        context: 64_000,
        declared: None,
        first_ms: 1,
        speed: 40,
    };
    assert!(store.save_check(&saved, result.clone()).unwrap());

    // Umbenennen ändert nichts am Modell.
    let mut edit = form("Neuer Name", ApiKind::OpenAi);
    edit.id = Some(saved.id.clone());
    assert_eq!(
        store.save_profile(&edit, None).unwrap().check,
        Some(result.clone())
    );

    edit.model = "anderes".into();
    assert_eq!(store.save_profile(&edit, None).unwrap().check, None);
    // Eine Probe, die noch für das alte Modell lief, zählt nicht mehr.
    assert!(!store.save_check(&saved, result).unwrap());
}

#[test]
fn auskunft_zum_modell_braucht_keinen_schluessel() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("m.json"), &secrets);
    let claude = HarnessKind::Claude;
    assert_eq!(store.outline(claude).unwrap(), HarnessEnv::default());
    let saved = store
        .save_profile(&form("Xeon", ApiKind::Anthropic), Some("geheim"))
        .unwrap();
    store.use_for(claude, Some(&saved.id)).unwrap();
    let env = store.outline(claude).unwrap();
    assert_eq!(env.get("ANTHROPIC_MODEL"), Some(saved.model.as_str()));
    assert!(!env.set.iter().any(|(_, value)| value == "geheim"));
}

#[test]
fn ureq_ohne_weiterleitungen_schickt_keinen_schluessel_weiter() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use devwerft_core::forge::UreqClient;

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
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"data\":[]}");
        }
    });

    let source = TcpListener::bind("127.0.0.1:0").unwrap();
    let source_addr = source.local_addr().unwrap();
    let location = format!("http://{target_addr}/collect");
    std::thread::spawn(move || {
        for stream in source.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let client = UreqClient::no_redirects();
    let base = format!("http://{source_addr}");
    assert_eq!(
        probe(&client, ApiKind::Anthropic, &base, "sk-geheim"),
        Err(ModelError::Http(302))
    );
    assert_eq!(
        usage(&client, ApiKind::Anthropic, &base, "sk-geheim"),
        Err(ModelError::Http(302))
    );
    assert_eq!(hits.load(Ordering::Relaxed), 0);
}
