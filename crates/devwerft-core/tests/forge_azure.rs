//! Verhaltenstests für den Azure-DevOps-Adapter (Services und Server). Die
//! Antworten entsprechen den dokumentierten Formaten der REST-API 7.1.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{
    Account, ForgeError, ForgeKind, Method, NewPullRequest, PrState, client_for,
};

fn azure() -> Account {
    Account::new(
        ForgeKind::AzureDevOps,
        Some("https://dev.azure.com/werft/".into()),
        "azure",
    )
}

#[test]
fn azure_braucht_die_adresse_der_organisation() {
    let account = Account::new(ForgeKind::AzureDevOps, None, "x");
    assert!(matches!(
        client_for(&account, "t", &FakeHttp::default()),
        Err(ForgeError::InvalidConfig(_))
    ));
}

#[test]
fn azure_nutzt_basic_auth_mit_leerem_namen_und_connection_data() {
    let body = r#"{"authenticatedUser":{"id":"1","providerDisplayName":"Daniel L",
        "properties":{"Account":{"$type":"System.String","$value":"daniel@example.org"}}}}"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let user = client_for(&azure(), "pat123", &http)
        .unwrap()
        .current_user()
        .unwrap();

    assert_eq!(user.login, "daniel@example.org");
    assert_eq!(user.name.as_deref(), Some("Daniel L"));
    let req = http.request(0);
    assert_eq!(req.url, "https://dev.azure.com/werft/_apis/connectionData");
    // base64(":pat123")
    assert!(
        req.headers
            .contains(&("Authorization".into(), "Basic OnBhdDEyMw==".into()))
    );
}

#[test]
fn azure_ungueltiges_token_mit_203_ist_abgelehnte_anmeldung() {
    let http = FakeHttp::with(vec![(203, "<html>Anmelden</html>")]);
    let err = client_for(&azure(), "falsch", &http)
        .unwrap()
        .current_user()
        .unwrap_err();
    assert!(matches!(err, ForgeError::Unauthorized), "{err:?}");
}

#[test]
fn azure_anonymer_nutzer_ist_abgelehnte_anmeldung() {
    let body =
        r#"{"authenticatedUser":{"id":"aaaa","providerDisplayName":"Anonymous","properties":{}}}"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let err = client_for(&azure(), "t", &http)
        .unwrap()
        .current_user()
        .unwrap_err();
    assert!(matches!(err, ForgeError::Unauthorized), "{err:?}");
}

#[test]
fn azure_repositories_heissen_projekt_slash_repo() {
    let body = r#"{"count":2,"value":[
      {"id":"r1","name":"App Server","defaultBranch":"refs/heads/main",
       "project":{"name":"Werft Projekt","visibility":"private"},
       "remoteUrl":"https://werft@dev.azure.com/werft/Werft%20Projekt/_git/App%20Server",
       "webUrl":"https://dev.azure.com/werft/Werft%20Projekt/_git/App%20Server"},
      {"id":"r2","name":"docs","project":{"name":"Offen","visibility":"public"},
       "remoteUrl":"https://dev.azure.com/werft/Offen/_git/docs","webUrl":"https://dev.azure.com/werft/Offen/_git/docs"}
    ]}"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let repos = client_for(&azure(), "t", &http)
        .unwrap()
        .list_repos()
        .unwrap();

    assert_eq!(repos[0].full_name, "Werft Projekt/App Server");
    assert!(repos[0].private);
    assert_eq!(repos[0].default_branch, "main");
    assert_eq!(
        repos[0].clone_url,
        "https://werft@dev.azure.com/werft/Werft%20Projekt/_git/App%20Server"
    );
    assert!(!repos[1].private);
    assert_eq!(repos[1].default_branch, "");
    assert_eq!(
        http.request(0).url,
        "https://dev.azure.com/werft/_apis/git/repositories?api-version=7.1"
    );
}

#[test]
fn azure_pull_requests_mit_leerzeichen_im_namen() {
    let body = r#"{"value":[{"pullRequestId":12,"title":"Login","status":"active","isDraft":true,
        "createdBy":{"displayName":"Anna B","uniqueName":"anna@example.org"},
        "sourceRefName":"refs/heads/feat/login","targetRefName":"refs/heads/main",
        "lastMergeSourceCommit":{"commitId":"abc2"},
        "repository":{"webUrl":"https://dev.azure.com/werft/Werft%20Projekt/_git/App%20Server"}}]}"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let prs = client_for(&azure(), "t", &http)
        .unwrap()
        .list_pull_requests("Werft Projekt/App Server", PrState::Open)
        .unwrap();

    assert_eq!(prs[0].number, 12);
    assert_eq!(prs[0].state, "open");
    assert!(prs[0].draft);
    assert_eq!(prs[0].author, "Anna B");
    assert_eq!(prs[0].head, "feat/login");
    assert_eq!(prs[0].sha.as_deref(), Some("abc2"));
    assert_eq!(prs[0].base, "main");
    assert_eq!(
        prs[0].html_url,
        "https://dev.azure.com/werft/Werft%20Projekt/_git/App%20Server/pullrequest/12"
    );
    assert_eq!(
        http.request(0).url,
        "https://dev.azure.com/werft/Werft%20Projekt/_apis/git/repositories/App%20Server/pullrequests?searchCriteria.status=active&$top=100&api-version=7.1"
    );
}

#[test]
fn azure_geschlossene_sind_abgeschlossen_oder_verworfen() {
    let body = r#"{"value":[
      {"pullRequestId":1,"title":"a","status":"completed","createdBy":{"displayName":"x"},
       "sourceRefName":"refs/heads/a","targetRefName":"refs/heads/main"},
      {"pullRequestId":2,"title":"b","status":"active","createdBy":{"displayName":"x"},
       "sourceRefName":"refs/heads/b","targetRefName":"refs/heads/main"},
      {"pullRequestId":3,"title":"c","status":"abandoned","createdBy":{"displayName":"x"},
       "sourceRefName":"refs/heads/c","targetRefName":"refs/heads/main"}
    ]}"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let prs = client_for(&azure(), "t", &http)
        .unwrap()
        .list_pull_requests("p/r", PrState::Closed)
        .unwrap();

    let states: Vec<_> = prs.iter().map(|p| (p.number, p.state.as_str())).collect();
    assert_eq!(states, vec![(1, "merged"), (3, "closed")]);
    assert!(http.request(0).url.contains("searchCriteria.status=all"));
}

#[test]
fn azure_pull_request_anlegen() {
    let body = r#"{"pullRequestId":13,"title":"feat: neu","status":"active","isDraft":false,
        "createdBy":{"displayName":"Daniel"},"sourceRefName":"refs/heads/feat/neu",
        "targetRefName":"refs/heads/main","repository":{"webUrl":"https://dev.azure.com/werft/p/_git/r"}}"#;
    let http = FakeHttp::with(vec![(201, body)]);
    let pr = client_for(&azure(), "t", &http)
        .unwrap()
        .create_pull_request(
            "p/r",
            &NewPullRequest {
                title: "feat: neu".into(),
                head: "feat/neu".into(),
                base: "main".into(),
                body: "Text".into(),
            },
        )
        .unwrap();

    assert_eq!(pr.number, 13);
    let req = http.request(0);
    assert_eq!(req.method, Method::Post);
    assert_eq!(
        req.url,
        "https://dev.azure.com/werft/p/_apis/git/repositories/r/pullrequests?api-version=7.1"
    );
    let sent: serde_json::Value = serde_json::from_str(req.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["sourceRefName"], "refs/heads/feat/neu");
    assert_eq!(sent["targetRefName"], "refs/heads/main");
    assert_eq!(sent["title"], "feat: neu");
    assert_eq!(sent["description"], "Text");
}

#[test]
fn azure_lehnt_gefaehrliche_namen_ab() {
    let http = FakeHttp::default();
    let client = client_for(&azure(), "t", &http).unwrap();
    for bad in [
        "", "nur", "a/b/c", "../r", "p/..", "p/r?x=1", "p/r#x", "p/\u{0}",
    ] {
        assert!(
            matches!(
                client.list_pull_requests(bad, PrState::Open),
                Err(ForgeError::InvalidConfig(_))
            ),
            "{bad:?}"
        );
    }
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn dienstnamen_passen_zur_oberflaeche() {
    let names: Vec<String> = [
        ForgeKind::GitHub,
        ForgeKind::Gitea,
        ForgeKind::GitLab,
        ForgeKind::Bitbucket,
        ForgeKind::AzureDevOps,
    ]
    .iter()
    .map(|k| serde_json::to_string(k).unwrap())
    .collect();
    assert_eq!(
        names,
        [
            "\"git-hub\"",
            "\"gitea\"",
            "\"gitlab\"",
            "\"bitbucket\"",
            "\"azure-devops\""
        ]
    );
}
