//! Verhaltenstests für die GitLab- und Bitbucket-Adapter. Die Antworten
//! entsprechen den dokumentierten Formaten der GitLab-API v4 und der
//! Bitbucket-Cloud-API 2.0.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{
    Account, ForgeError, ForgeKind, Method, NewPullRequest, PrState, client_for,
};

fn gitlab() -> Account {
    Account::new(ForgeKind::GitLab, None, "gitlab")
}

fn bitbucket() -> Account {
    Account::new(ForgeKind::Bitbucket, None, "bitbucket").with_username("daniel@example.org")
}

fn header(req: &devwerft_core::forge::HttpRequest, name: &str) -> Option<String> {
    req.headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.clone())
}

fn new_pr() -> NewPullRequest {
    NewPullRequest {
        title: "feat: neu".into(),
        head: "feat/neu".into(),
        base: "main".into(),
        body: "Beschreibung".into(),
    }
}

// ---------- GitLab ----------

#[test]
fn gitlab_com_nutzt_api_v4_und_bearer_token() {
    let http = FakeHttp::with(vec![(200, r#"{"username":"daniel","name":"Daniel L"}"#)]);
    let user = client_for(&gitlab(), "glpat-x", &http)
        .unwrap()
        .current_user()
        .unwrap();

    assert_eq!(user.login, "daniel");
    assert_eq!(user.name.as_deref(), Some("Daniel L"));
    let req = http.request(0);
    assert_eq!(req.url, "https://gitlab.com/api/v4/user");
    assert_eq!(
        header(&req, "Authorization").as_deref(),
        Some("Bearer glpat-x")
    );
}

#[test]
fn gitlab_selbst_gehostet_nutzt_eigene_adresse() {
    let account = Account::new(
        ForgeKind::GitLab,
        Some("https://gitlab.firma.de/".into()),
        "x",
    );
    let http = FakeHttp::with(vec![(200, r#"{"username":"d"}"#)]);
    client_for(&account, "t", &http)
        .unwrap()
        .current_user()
        .unwrap();
    assert_eq!(http.request(0).url, "https://gitlab.firma.de/api/v4/user");
}

#[test]
fn gitlab_projekte_werden_einheitlich_abgebildet() {
    let body = r#"[
      {"path_with_namespace":"gruppe/unter/projekt","visibility":"internal","default_branch":"main",
       "http_url_to_repo":"https://gitlab.com/gruppe/unter/projekt.git",
       "web_url":"https://gitlab.com/gruppe/unter/projekt","description":"Test"},
      {"path_with_namespace":"daniel/offen","visibility":"public","default_branch":null,
       "http_url_to_repo":"https://gitlab.com/daniel/offen.git","web_url":"https://gitlab.com/daniel/offen",
       "description":null}
    ]"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let repos = client_for(&gitlab(), "t", &http)
        .unwrap()
        .list_repos()
        .unwrap();

    assert_eq!(repos.len(), 2);
    assert_eq!(repos[0].full_name, "gruppe/unter/projekt");
    assert!(repos[0].private, "internal zählt als nicht öffentlich");
    assert_eq!(
        repos[0].clone_url,
        "https://gitlab.com/gruppe/unter/projekt.git"
    );
    assert!(!repos[1].private);
    assert_eq!(repos[1].default_branch, "");
    let url = http.request(0).url;
    assert!(
        url.starts_with("https://gitlab.com/api/v4/projects?membership=true"),
        "{url}"
    );
}

#[test]
fn gitlab_merge_requests_mit_verschachtelter_gruppe() {
    let body = r#"[{"iid":7,"title":"Login","state":"opened","draft":true,
        "author":{"username":"anna"},"source_branch":"feat/login","sha":"abc3","target_branch":"main",
        "web_url":"https://gitlab.com/g/u/p/-/merge_requests/7"}]"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let prs = client_for(&gitlab(), "t", &http)
        .unwrap()
        .list_pull_requests("g/u/p", PrState::Open)
        .unwrap();

    assert_eq!(prs[0].number, 7);
    assert_eq!(prs[0].state, "open");
    assert!(prs[0].draft);
    assert_eq!(prs[0].author, "anna");
    assert_eq!(prs[0].head, "feat/login");
    assert_eq!(prs[0].sha.as_deref(), Some("abc3"));
    assert_eq!(prs[0].base, "main");
    assert_eq!(
        http.request(0).url,
        "https://gitlab.com/api/v4/projects/g%2Fu%2Fp/merge_requests?state=opened&per_page=100"
    );
}

#[test]
fn gitlab_merge_request_anlegen() {
    let body = r#"{"iid":8,"title":"feat: neu","state":"opened","author":{"username":"daniel"},
        "source_branch":"feat/neu","target_branch":"main","web_url":"https://gitlab.com/d/r/-/merge_requests/8"}"#;
    let http = FakeHttp::with(vec![(201, body)]);
    let pr = client_for(&gitlab(), "t", &http)
        .unwrap()
        .create_pull_request("d/r", &new_pr())
        .unwrap();

    assert_eq!(pr.number, 8);
    let req = http.request(0);
    assert_eq!(req.method, Method::Post);
    assert_eq!(
        req.url,
        "https://gitlab.com/api/v4/projects/d%2Fr/merge_requests"
    );
    let sent: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["source_branch"], "feat/neu");
    assert_eq!(sent["target_branch"], "main");
    assert_eq!(sent["title"], "feat: neu");
    assert_eq!(sent["description"], "Beschreibung");
}

#[test]
fn gitlab_fehlermeldungen_als_liste_werden_lesbar() {
    let http = FakeHttp::with(vec![(
        409,
        r#"{"message":["Another open merge request already exists for this source branch"]}"#,
    )]);
    let err = client_for(&gitlab(), "t", &http)
        .unwrap()
        .create_pull_request("d/r", &new_pr())
        .unwrap_err();
    match err {
        ForgeError::Api { status, message } => {
            assert_eq!(status, 409);
            assert!(message.contains("Another open merge request"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

// ---------- Bitbucket ----------

#[test]
fn bitbucket_braucht_die_e_mail_des_kontos() {
    let account = Account::new(ForgeKind::Bitbucket, None, "bb");
    let http = FakeHttp::default();
    assert!(matches!(
        client_for(&account, "t", &http),
        Err(ForgeError::InvalidConfig(_))
    ));
}

#[test]
fn bitbucket_data_center_ist_noch_nicht_unterstuetzt() {
    let account = Account::new(
        ForgeKind::Bitbucket,
        Some("https://bitbucket.firma.de".into()),
        "bb",
    )
    .with_username("d@example.org");
    let http = FakeHttp::default();
    assert!(matches!(
        client_for(&account, "t", &http),
        Err(ForgeError::InvalidConfig(_))
    ));
}

#[test]
fn bitbucket_nutzt_basic_auth_mit_e_mail_und_api_token() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"username":"daniel_l","display_name":"Daniel L","type":"user"}"#,
    )]);
    let user = client_for(&bitbucket(), "ATATT-geheim", &http)
        .unwrap()
        .current_user()
        .unwrap();

    assert_eq!(user.login, "daniel_l");
    assert_eq!(user.name.as_deref(), Some("Daniel L"));
    let req = http.request(0);
    assert_eq!(req.url, "https://api.bitbucket.org/2.0/user");
    // base64("daniel@example.org:ATATT-geheim")
    assert_eq!(
        header(&req, "Authorization").as_deref(),
        Some("Basic ZGFuaWVsQGV4YW1wbGUub3JnOkFUQVRULWdlaGVpbQ==")
    );
}

#[test]
fn bitbucket_repositories_werden_einheitlich_abgebildet() {
    let body = r#"{"pagelen":50,"values":[
      {"full_name":"werft/app","is_private":true,"description":"",
       "mainbranch":{"name":"main","type":"branch"},
       "links":{"html":{"href":"https://bitbucket.org/werft/app"},
                "clone":[{"name":"https","href":"https://daniel_l@bitbucket.org/werft/app.git"},
                         {"name":"ssh","href":"git@bitbucket.org:werft/app.git"}]}},
      {"full_name":"werft/leer","is_private":false,"mainbranch":null,
       "links":{"html":{"href":"https://bitbucket.org/werft/leer"},"clone":[]}}
    ]}"#;
    let workspaces = r#"{"values":[{"type":"workspace_access","administrator":true,
        "workspace":{"type":"workspace_base","slug":"werft"}}]}"#;
    let http = FakeHttp::with(vec![(200, workspaces), (200, body)]);
    let repos = client_for(&bitbucket(), "t", &http)
        .unwrap()
        .list_repos()
        .unwrap();

    assert_eq!(repos[0].full_name, "werft/app");
    assert!(repos[0].private);
    assert_eq!(repos[0].default_branch, "main");
    assert_eq!(
        repos[0].clone_url,
        "https://daniel_l@bitbucket.org/werft/app.git"
    );
    assert_eq!(repos[0].html_url, "https://bitbucket.org/werft/app");
    assert_eq!(
        repos[0].description, None,
        "leere Beschreibung wird zu None"
    );
    assert_eq!(repos[1].default_branch, "");
    let url = http.request(1).url;
    assert!(
        url.starts_with("https://api.bitbucket.org/2.0/repositories/werft?role=member"),
        "{url}"
    );
}

#[test]
fn bitbucket_pull_requests_und_status() {
    let body = r#"{"values":[{"id":3,"title":"Fix","state":"MERGED","draft":false,
        "author":{"display_name":"Anna B","nickname":"anna"},
        "source":{"branch":{"name":"fix/x"},"commit":{"hash":"abc4"}},"destination":{"branch":{"name":"main"}},
        "links":{"html":{"href":"https://bitbucket.org/werft/app/pull-requests/3"}}}]}"#;
    let http = FakeHttp::with(vec![(200, body), (200, r#"{"values":[]}"#)]);
    let client = client_for(&bitbucket(), "t", &http).unwrap();

    let prs = client
        .list_pull_requests("werft/app", PrState::Closed)
        .unwrap();
    assert_eq!(prs[0].number, 3);
    assert_eq!(prs[0].state, "merged");
    assert_eq!(prs[0].author, "anna");
    assert_eq!(prs[0].head, "fix/x");
    assert_eq!(prs[0].sha.as_deref(), Some("abc4"));
    assert_eq!(prs[0].base, "main");
    assert_eq!(
        prs[0].html_url,
        "https://bitbucket.org/werft/app/pull-requests/3"
    );
    assert_eq!(
        http.request(0).url,
        "https://api.bitbucket.org/2.0/repositories/werft/app/pullrequests?pagelen=50&state=MERGED&state=DECLINED&state=SUPERSEDED"
    );

    client
        .list_pull_requests("werft/app", PrState::Open)
        .unwrap();
    assert_eq!(
        http.request(1).url,
        "https://api.bitbucket.org/2.0/repositories/werft/app/pullrequests?pagelen=50&state=OPEN"
    );
}

#[test]
fn bitbucket_pull_request_anlegen() {
    let body = r#"{"id":4,"title":"feat: neu","state":"OPEN","author":{"display_name":"Daniel"},
        "source":{"branch":{"name":"feat/neu"}},"destination":{"branch":{"name":"main"}},
        "links":{"html":{"href":"https://bitbucket.org/werft/app/pull-requests/4"}}}"#;
    let http = FakeHttp::with(vec![(201, body)]);
    let pr = client_for(&bitbucket(), "t", &http)
        .unwrap()
        .create_pull_request("werft/app", &new_pr())
        .unwrap();

    assert_eq!(pr.number, 4);
    assert_eq!(pr.state, "open");
    assert_eq!(pr.author, "Daniel");
    let req = http.request(0);
    assert_eq!(req.method, Method::Post);
    assert_eq!(
        req.url,
        "https://api.bitbucket.org/2.0/repositories/werft/app/pullrequests"
    );
    let sent: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["title"], "feat: neu");
    assert_eq!(sent["description"], "Beschreibung");
    assert_eq!(sent["source"]["branch"]["name"], "feat/neu");
    assert_eq!(sent["destination"]["branch"]["name"], "main");
}

#[test]
fn bitbucket_fehlermeldung_aus_error_objekt() {
    let http = FakeHttp::with(vec![(
        400,
        r#"{"type":"error","error":{"message":"There are no changes to be pulled"}}"#,
    )]);
    let err = client_for(&bitbucket(), "t", &http)
        .unwrap()
        .create_pull_request("werft/app", &new_pr())
        .unwrap_err();
    match err {
        ForgeError::Api { status, message } => {
            assert_eq!(status, 400);
            assert_eq!(message, "There are no changes to be pulled");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn ungueltige_repository_pfade_werden_abgelehnt() {
    let http = FakeHttp::default();
    let gl = client_for(&gitlab(), "t", &http).unwrap();
    for bad in ["", "nur", "a//b", "../x", "a/../b", "a b/c"] {
        assert!(
            matches!(
                gl.list_pull_requests(bad, PrState::Open),
                Err(ForgeError::InvalidConfig(_))
            ),
            "gitlab {bad}"
        );
    }
    let bb = client_for(&bitbucket(), "t", &http).unwrap();
    for bad in ["a/b/c", "nur", "../x"] {
        assert!(
            matches!(
                bb.list_pull_requests(bad, PrState::Open),
                Err(ForgeError::InvalidConfig(_))
            ),
            "bitbucket {bad}"
        );
    }
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn zu_viele_anfragen_werden_verstaendlich_gemeldet() {
    let http = FakeHttp::with(vec![(429, r#"{"message":"Rate limit exceeded"}"#)]);
    let err = client_for(&gitlab(), "t", &http)
        .unwrap()
        .current_user()
        .unwrap_err();
    assert!(
        matches!(err, ForgeError::RateLimited { until: None }),
        "{err:?}"
    );
}
