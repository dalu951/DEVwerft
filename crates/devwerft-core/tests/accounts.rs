//! Konten: Metadaten in einer JSON-Datei, Tokens nur im Secret-Store.

use std::cell::RefCell;
use std::collections::HashMap;

use devwerft_core::forge::{
    AccountStore, ForgeError, ForgeKind, HttpClient, HttpRequest, HttpResponse, SecretStore,
};
use tempfile::TempDir;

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

struct StaticHttp(u16, &'static str);

impl HttpClient for StaticHttp {
    fn send(&self, _: HttpRequest) -> Result<HttpResponse, ForgeError> {
        Ok(HttpResponse {
            status: self.0,
            body: self.1.to_string(),
        })
    }
}

#[test]
fn konto_wird_nach_erfolgreicher_pruefung_gespeichert_ohne_token_in_der_datei() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("accounts.json");
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&file, &secrets);
    let http = StaticHttp(200, r#"{"login":"dalu951"}"#);

    let added = store
        .add(ForgeKind::GitHub, None, None, "sehr-geheimes-token", &http)
        .unwrap();

    assert_eq!(added.account.id, "github.com/dalu951");
    assert_eq!(added.user.login, "dalu951");
    let on_disk = std::fs::read_to_string(&file).unwrap();
    assert!(!on_disk.contains("sehr-geheimes-token"));
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(store.token(&added.account).unwrap(), "sehr-geheimes-token");
}

#[test]
fn falsches_token_speichert_nichts() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("accounts.json");
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&file, &secrets);

    let err = store
        .add(
            ForgeKind::GitHub,
            None,
            None,
            "falsch",
            &StaticHttp(401, "{}"),
        )
        .unwrap_err();

    assert!(matches!(err, ForgeError::Unauthorized));
    assert!(store.list().unwrap().is_empty());
    assert!(secrets.0.borrow().is_empty());
}

#[test]
fn gitea_konto_traegt_den_host_in_der_id_und_ersetzt_doppelte() {
    let dir = TempDir::new().unwrap();
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&dir.path().join("a.json"), &secrets);
    let http = StaticHttp(200, r#"{"login":"daniel"}"#);

    store
        .add(
            ForgeKind::Gitea,
            Some("https://git.example.org/".into()),
            None,
            "t1",
            &http,
        )
        .unwrap();
    let again = store
        .add(
            ForgeKind::Gitea,
            Some("https://git.example.org".into()),
            None,
            "t2",
            &http,
        )
        .unwrap();

    assert_eq!(again.account.id, "git.example.org/daniel");
    assert_eq!(store.list().unwrap().len(), 1);
    assert_eq!(store.token(&again.account).unwrap(), "t2");
}

#[test]
fn entfernen_loescht_auch_das_token() {
    let dir = TempDir::new().unwrap();
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&dir.path().join("a.json"), &secrets);
    let added = store
        .add(
            ForgeKind::GitHub,
            None,
            None,
            "t",
            &StaticHttp(200, r#"{"login":"x"}"#),
        )
        .unwrap();

    store.remove(&added.account.id).unwrap();

    assert!(store.list().unwrap().is_empty());
    assert!(secrets.0.borrow().is_empty());
}

#[test]
fn fehlende_datei_bedeutet_keine_konten() {
    let dir = TempDir::new().unwrap();
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&dir.path().join("gibt-es-nicht/a.json"), &secrets);
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn bitbucket_konto_speichert_e_mail_in_der_datei_und_token_im_schluesselbund() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("accounts.json");
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&file, &secrets);
    let http = StaticHttp(200, r#"{"username":"daniel_l","display_name":"Daniel"}"#);

    let added = store
        .add(
            ForgeKind::Bitbucket,
            None,
            Some(" daniel@example.org ".into()),
            "ATATT-geheim",
            &http,
        )
        .unwrap();

    assert_eq!(added.account.id, "bitbucket.org/daniel_l");
    assert_eq!(
        added.account.username.as_deref(),
        Some("daniel@example.org")
    );
    let on_disk = std::fs::read_to_string(&file).unwrap();
    assert!(on_disk.contains("daniel@example.org"));
    assert!(!on_disk.contains("ATATT-geheim"));
    assert_eq!(store.token(&added.account).unwrap(), "ATATT-geheim");
}

#[test]
fn gitlab_konto_ohne_adresse_gehoert_zu_gitlab_com() {
    let dir = TempDir::new().unwrap();
    let secrets = MemorySecrets::default();
    let store = AccountStore::new(&dir.path().join("a.json"), &secrets);
    let added = store
        .add(
            ForgeKind::GitLab,
            None,
            None,
            "glpat",
            &StaticHttp(200, r#"{"username":"daniel"}"#),
        )
        .unwrap();
    assert_eq!(added.account.id, "gitlab.com/daniel");
    assert_eq!(added.account.username, None);
}

#[test]
fn alte_kontodatei_ohne_username_bleibt_lesbar() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("a.json");
    std::fs::write(
        &file,
        r#"[{"id":"github.com/x","kind":"git-hub","base_url":null}]"#,
    )
    .unwrap();
    let secrets = MemorySecrets::default();
    let accounts = AccountStore::new(&file, &secrets).list().unwrap();
    assert_eq!(accounts[0].username, None);
}
