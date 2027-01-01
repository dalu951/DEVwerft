//! Verhaltenstests für die Anbieter-Adapter. HTTP läuft über einen Fake, die
//! Antworten entsprechen den dokumentierten Formaten der GitHub- und Gitea-API.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{
    Account, ForgeError, ForgeKind, Method, NewPullRequest, PrState, client_for,
};

fn github() -> Account {
    Account::new(ForgeKind::GitHub, None, "github-privat")
}

fn gitea(base: &str) -> Account {
    Account::new(ForgeKind::Gitea, Some(base.to_string()), "eigenes-gitea")
}

#[test]
fn github_nutzt_api_github_com_und_bearer_token() {
    let http = FakeHttp::with(vec![(200, r#"{"login":"dalu951","name":"Daniel"}"#)]);
    let user = client_for(&github(), "geheim", &http)
        .unwrap()
        .current_user()
        .unwrap();

    assert_eq!(user.login, "dalu951");
    let req = http.request(0);
    assert_eq!(req.method, Method::Get);
    assert_eq!(req.url, "https://api.github.com/user");
    assert!(
        req.headers
            .contains(&("Authorization".into(), "Bearer geheim".into()))
    );
    assert!(req.headers.iter().any(|(k, _)| k == "User-Agent"));
}

#[test]
fn github_enterprise_nutzt_api_v3() {
    let account = Account::new(
        ForgeKind::GitHub,
        Some("https://git.firma.de/".into()),
        "ghe",
    );
    let http = FakeHttp::with(vec![(200, r#"{"login":"x"}"#)]);
    client_for(&account, "t", &http)
        .unwrap()
        .current_user()
        .unwrap();
    assert_eq!(http.request(0).url, "https://git.firma.de/api/v3/user");
}

#[test]
fn gitea_nutzt_api_v1_und_token_header() {
    let http = FakeHttp::with(vec![(200, r#"{"login":"daniel","full_name":"Daniel"}"#)]);
    let user = client_for(&gitea("https://git.example.org"), "abc", &http)
        .unwrap()
        .current_user()
        .unwrap();

    assert_eq!(user.login, "daniel");
    assert_eq!(user.name.as_deref(), Some("Daniel"));
    let req = http.request(0);
    assert_eq!(req.url, "https://git.example.org/api/v1/user");
    assert!(
        req.headers
            .contains(&("Authorization".into(), "token abc".into()))
    );
}

#[test]
fn gitea_ohne_basis_url_ist_ein_fehler() {
    let account = Account::new(ForgeKind::Gitea, None, "kaputt");
    let http = FakeHttp::default();
    assert!(matches!(
        client_for(&account, "t", &http),
        Err(ForgeError::InvalidConfig(_))
    ));
}

#[test]
fn nur_https_ausser_fuer_localhost() {
    let http = FakeHttp::default();
    assert!(matches!(
        client_for(&gitea("http://git.example.org"), "t", &http),
        Err(ForgeError::InvalidConfig(_))
    ));
    assert!(client_for(&gitea("http://localhost:3000"), "t", &http).is_ok());
    assert!(client_for(&gitea("http://localhost:3000/"), "t", &http).is_ok());
    assert!(client_for(&gitea("http://127.0.0.1:3000/"), "t", &http).is_ok());
    assert!(client_for(&gitea("http://[::1]:3000/"), "t", &http).is_ok());
}

#[test]
fn basis_url_weist_userinfo_query_backslash_und_steuerzeichen_ab() {
    let http = FakeHttp::default();
    for bad in [
        "https://user:pass@github.com",
        "http://127.0.0.1@evil.example",
        "https://github.com\\evil",
        "https://github.com/api?token=x",
        "https://github.com/api#frag",
        "https://github.com/\nX",
        "http://192.168.1.10:3000",
    ] {
        assert!(
            matches!(
                client_for(&gitea(bad), "t", &http),
                Err(ForgeError::InvalidConfig(_))
            ),
            "sollte abgelehnt werden: {bad:?}"
        );
    }
}

#[test]
fn repos_werden_einheitlich_abgebildet() {
    let gh = r#"[{"full_name":"dalu951/devwerft","private":true,"default_branch":"main",
        "clone_url":"https://github.com/dalu951/devwerft.git","html_url":"https://github.com/dalu951/devwerft","description":null}]"#;
    let http = FakeHttp::with(vec![(200, gh)]);
    let repos = client_for(&github(), "t", &http)
        .unwrap()
        .list_repos()
        .unwrap();
    assert_eq!(repos[0].full_name, "dalu951/devwerft");
    assert!(repos[0].private);
    assert_eq!(repos[0].default_branch, "main");
    assert!(
        http.request(0)
            .url
            .starts_with("https://api.github.com/user/repos?")
    );

    let gt = r#"[{"full_name":"daniel/tool","private":false,"default_branch":"dev",
        "clone_url":"https://git.example.org/daniel/tool.git","html_url":"https://git.example.org/daniel/tool"}]"#;
    let http = FakeHttp::with(vec![(200, gt)]);
    let repos = client_for(&gitea("https://git.example.org"), "t", &http)
        .unwrap()
        .list_repos()
        .unwrap();
    assert_eq!(repos[0].default_branch, "dev");
    assert!(
        http.request(0)
            .url
            .starts_with("https://git.example.org/api/v1/user/repos?")
    );
}

/// GitHub und Gitea nennen auch Zusammengeführtes „closed“.
#[test]
fn zusammengefuehrt_ist_mehr_als_geschlossen() {
    let pull = |number: u8, merged: &str| {
        format!(
            r#"{{"number":{number},"title":"x","state":"closed","merged_at":{merged},"user":{{"login":"a"}},
            "head":{{"ref":"b"}},"base":{{"ref":"main"}},"html_url":"https://example.org/7"}}"#
        )
    };
    let body = format!(
        "[{},{}]",
        pull(8, "\"2026-06-01T08:00:00Z\""),
        pull(7, "null")
    );
    let http = FakeHttp::with(vec![(200, &body)]);
    let forge = client_for(&github(), "t", &http).unwrap();
    let prs = forge.list_pull_requests("a/b", PrState::All).unwrap();
    let states: Vec<&str> = prs.iter().map(|pr| pr.state.as_str()).collect();
    assert_eq!(states, ["merged", "closed"]);
}

#[test]
fn pull_requests_auflisten() {
    let body = r#"[{"number":7,"title":"feat: x","state":"open","draft":false,
        "user":{"login":"dalu951"},"head":{"ref":"feat/x","sha":"abc1"},"base":{"ref":"main"},
        "html_url":"https://github.com/dalu951/devwerft/pull/7"}]"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let prs = client_for(&github(), "t", &http)
        .unwrap()
        .list_pull_requests("dalu951/devwerft", PrState::Open)
        .unwrap();

    assert_eq!(prs[0].number, 7);
    assert_eq!(prs[0].author, "dalu951");
    assert_eq!(prs[0].head, "feat/x");
    assert_eq!(prs[0].sha.as_deref(), Some("abc1"));
    assert_eq!(prs[0].base, "main");
    assert_eq!(
        http.request(0).url,
        "https://api.github.com/repos/dalu951/devwerft/pulls?state=open&per_page=100"
    );
}

#[test]
fn gitea_pull_requests_nutzen_limit_statt_per_page() {
    let body = r#"[{"number":3,"title":"t","state":"open","user":{"login":"d"},
        "head":{"ref":"a"},"base":{"ref":"main"},"html_url":"https://g/p/3"}]"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let prs = client_for(&gitea("https://g.example"), "t", &http)
        .unwrap()
        .list_pull_requests("d/r", PrState::All)
        .unwrap();
    assert!(!prs[0].draft);
    assert_eq!(
        http.request(0).url,
        "https://g.example/api/v1/repos/d/r/pulls?state=all&limit=50"
    );
}

#[test]
fn pull_request_anlegen_sendet_json() {
    let body = r#"{"number":12,"title":"feat: neu","state":"open","draft":false,"user":{"login":"d"},
        "head":{"ref":"feat/neu"},"base":{"ref":"main"},"html_url":"https://github.com/d/r/pull/12"}"#;
    let http = FakeHttp::with(vec![(201, body)]);
    let pr = client_for(&github(), "t", &http)
        .unwrap()
        .create_pull_request(
            "d/r",
            &NewPullRequest {
                title: "feat: neu".into(),
                head: "feat/neu".into(),
                base: "main".into(),
                body: "Beschreibung".into(),
            },
        )
        .unwrap();

    assert_eq!(pr.number, 12);
    let req = http.request(0);
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, "https://api.github.com/repos/d/r/pulls");
    let sent: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["head"], "feat/neu");
    assert_eq!(sent["base"], "main");
    assert!(
        req.headers
            .contains(&("Content-Type".into(), "application/json".into()))
    );
}

#[test]
fn http_fehler_werden_verstaendlich_gemeldet() {
    let http = FakeHttp::with(vec![(401, r#"{"message":"Bad credentials"}"#)]);
    let err = client_for(&github(), "falsch", &http)
        .unwrap()
        .current_user()
        .unwrap_err();
    assert!(matches!(err, ForgeError::Unauthorized), "{err:?}");

    let http = FakeHttp::with(vec![(404, r#"{"message":"Not Found"}"#)]);
    let err = client_for(&github(), "t", &http)
        .unwrap()
        .list_pull_requests("a/b", PrState::Open)
        .unwrap_err();
    assert!(matches!(err, ForgeError::NotFound), "{err:?}");

    let http = FakeHttp::with(vec![(422, r#"{"message":"Validation Failed"}"#)]);
    let err = client_for(&github(), "t", &http)
        .unwrap()
        .current_user()
        .unwrap_err();
    match err {
        ForgeError::Api { status, message } => {
            assert_eq!(status, 422);
            assert_eq!(message, "Validation Failed");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn ungueltiger_repo_name_wird_nicht_gesendet() {
    let http = FakeHttp::default();
    let client = client_for(&github(), "t", &http).unwrap();
    for bad in ["", "ohne-slash", "a/b/c", "../x", "a/../b", "a b/c"] {
        assert!(
            matches!(
                client.list_pull_requests(bad, PrState::Open),
                Err(ForgeError::InvalidConfig(_))
            ),
            "{bad}"
        );
    }
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn token_steht_nie_im_debug_text_des_kontos() {
    let account = github();
    assert!(!format!("{account:?}").contains("geheim"));
}
