//! Tests für PR-Details, Merge, Kommentare und Issues über alle Adapter.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{
    Account, ForgeError, ForgeKind, MergeMethod, Method, NewIssue, client_for,
};

#[test]
fn github_pr_detail_merge_und_issue_erstellen() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"number":7,"title":"Fix","body":"Beschreibung","mergeable":true,"state":"open","draft":false,"user":{"login":"ada"},"head":{"ref":"feat"},"base":{"ref":"main"},"html_url":"https://github.com/a/b/pull/7"}"#,
        ),
        (
            200,
            r#"[{"id":11,"user":{"login":"bob"},"body":"Sieht gut aus","created_at":"2026-12-01T10:00:00Z"}]"#,
        ),
        (200, r#"{"merged":true}"#),
        (
            201,
            r#"{"number":12,"title":"Bug","body":"Crash","labels":[{"name":"bug"}],"user":{"login":"ada"},"updated_at":"2026-12-01T10:00:00Z","comments":0,"html_url":"https://github.com/a/b/issues/12"}"#,
        ),
    ]);
    let account = Account::new(ForgeKind::GitHub, None, "gh");
    let forge = client_for(&account, "tok", &http).unwrap();

    let detail = forge.get_pull_request_detail("a/b", 7).unwrap();
    assert_eq!(detail.pr.number, 7);
    assert_eq!(detail.body, "Beschreibung");
    assert_eq!(detail.mergeable, Some(true));
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.comments[0].author, "bob");

    forge
        .merge_pull_request("a/b", 7, MergeMethod::Squash)
        .unwrap();
    assert_eq!(http.request(2).method, Method::Put);
    assert!(http.request(2).url.ends_with("/repos/a/b/pulls/7/merge"));
    assert!(
        http.request(2)
            .body
            .as_deref()
            .unwrap()
            .contains("\"squash\"")
    );

    let issue = forge
        .create_issue(
            "a/b",
            &NewIssue {
                title: "Bug".into(),
                body: "Crash".into(),
                labels: vec!["bug".into()],
            },
        )
        .unwrap();
    assert_eq!(issue.number, 12);
    assert_eq!(issue.labels, vec!["bug"]);
    assert_eq!(http.request(3).method, Method::Post);
}

#[test]
fn gitea_nutzt_post_und_do_beim_merge() {
    let http = FakeHttp::with(vec![(200, r#"{}"#)]);
    let account = Account::new(
        ForgeKind::Gitea,
        Some("https://git.example.org".into()),
        "gt",
    );
    let forge = client_for(&account, "tok", &http).unwrap();
    forge
        .merge_pull_request("a/b", 3, MergeMethod::Rebase)
        .unwrap();
    assert_eq!(http.request(0).method, Method::Post);
    assert!(
        http.request(0)
            .body
            .as_deref()
            .unwrap()
            .contains("\"Do\":\"rebase\"")
    );
}

#[test]
fn gitlab_pr_detail_merge_und_issue() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"iid":5,"title":"MR","description":"Text","merge_status":"can_be_merged","state":"opened","draft":false,"author":{"username":"ada"},"source_branch":"f","target_branch":"main","web_url":"https://gitlab.com/g/p/-/merge_requests/5"}"#,
        ),
        (
            200,
            r#"[{"id":1,"system":true,"author":{"username":"bot"},"body":"sys","created_at":"t"},{"id":2,"system":false,"author":{"username":"bob"},"body":"hi","created_at":"t2"}]"#,
        ),
        (200, r#"{"state":"merged"}"#),
        (
            201,
            r#"{"iid":9,"title":"Task","description":"d","labels":["p1"],"author":{"username":"ada"},"updated_at":"t","user_notes_count":0,"web_url":"https://gitlab.com/g/p/-/issues/9"}"#,
        ),
    ]);
    let account = Account::new(ForgeKind::GitLab, None, "gl");
    let forge = client_for(&account, "tok", &http).unwrap();
    let detail = forge.get_pull_request_detail("g/p", 5).unwrap();
    assert_eq!(detail.mergeable, Some(true));
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.comments[0].body, "hi");

    assert!(matches!(
        forge.merge_pull_request("g/p", 5, MergeMethod::Rebase),
        Err(ForgeError::Unsupported(_))
    ));
    forge
        .merge_pull_request("g/p", 5, MergeMethod::Squash)
        .unwrap();
    assert_eq!(http.request(2).method, Method::Put);

    let issue = forge
        .create_issue(
            "g/p",
            &NewIssue {
                title: "Task".into(),
                body: "d".into(),
                labels: vec!["p1".into()],
            },
        )
        .unwrap();
    assert_eq!(issue.number, 9);
}

#[test]
fn bitbucket_cloud_pr_aktionen_und_kein_issue_anlegen() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"id":4,"title":"PR","description":"Desc","state":"OPEN","draft":false,"author":{"nickname":"ada"},"source":{"branch":{"name":"f"}},"destination":{"branch":{"name":"main"}},"links":{"html":{"href":"https://bitbucket.org/a/b/pull-requests/4"}}}"#,
        ),
        (
            200,
            r#"{"values":[{"id":2,"user":{"nickname":"bob"},"content":{"raw":"ok"},"created_on":"t"}]}"#,
        ),
        (200, r#"{"state":"MERGED"}"#),
    ]);
    let account = Account::new(ForgeKind::Bitbucket, None, "bb").with_username("a@b.de");
    let forge = client_for(&account, "tok", &http).unwrap();
    let detail = forge.get_pull_request_detail("a/b", 4).unwrap();
    assert_eq!(detail.comments.len(), 1);
    forge
        .merge_pull_request("a/b", 4, MergeMethod::Merge)
        .unwrap();
    assert!(matches!(
        forge.create_issue(
            "a/b",
            &NewIssue {
                title: "x".into(),
                body: String::new(),
                labels: vec![]
            }
        ),
        Err(ForgeError::Unsupported(_))
    ));
}

#[test]
fn bitbucket_server_detail_und_merge_mit_version() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"id":8,"version":3,"title":"PR","description":"Desc","state":"OPEN","draft":false,"author":{"user":{"name":"ada"}},"fromRef":{"displayId":"f"},"toRef":{"displayId":"main"},"links":{}}"#,
        ),
        (
            200,
            r#"{"values":[{"action":"COMMENTED","comment":{"id":9,"author":{"name":"bob"},"text":"lgtm","createdDate":1700000000000}},{"action":"OPENED"}]}"#,
        ),
        (
            200,
            r#"{"id":8,"version":3,"title":"PR","state":"OPEN","fromRef":{"displayId":"f"},"toRef":{"displayId":"main"},"links":{}}"#,
        ),
        (200, r#"{"state":"MERGED"}"#),
    ]);
    let account = Account::new(
        ForgeKind::BitbucketServer,
        Some("https://bb.firma.de".into()),
        "bbs",
    )
    .with_username("ada");
    let forge = client_for(&account, "tok", &http).unwrap();
    let detail = forge.get_pull_request_detail("PROJ/repo", 8).unwrap();
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.comments[0].body, "lgtm");
    forge
        .merge_pull_request("PROJ/repo", 8, MergeMethod::Merge)
        .unwrap();
    assert!(
        http.request(3)
            .url
            .ends_with("/pull-requests/8/merge?version=3")
    );
}

#[test]
fn azure_devops_detail_merge_und_work_item() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"pullRequestId":10,"title":"AZ","description":"Body","mergeStatus":"succeeded","status":"active","createdBy":{"displayName":"Ada"},"sourceRefName":"refs/heads/f","targetRefName":"refs/heads/main","repository":{"webUrl":"https://dev.azure.com/o/p/_git/r"}}"#,
        ),
        (
            200,
            r#"{"value":[{"comments":[{"id":1,"commentType":1,"author":{"displayName":"Bob"},"content":"LGTM","publishedDate":"t"},{"id":2,"commentType":3,"content":"system"}]}]}"#,
        ),
        (200, r#"{"lastMergeSourceCommit":{"commitId":"abc123"}}"#),
        (200, r#"{"status":"completed"}"#),
        (
            200,
            r#"{"id":42,"fields":{"System.Title":"Issue","System.Description":"<p>D</p>","System.Tags":"bug"}}"#,
        ),
    ]);
    let account = Account::new(
        ForgeKind::AzureDevOps,
        Some("https://dev.azure.com/o".into()),
        "az",
    );
    let forge = client_for(&account, "tok", &http).unwrap();
    let detail = forge.get_pull_request_detail("p/r", 10).unwrap();
    assert_eq!(detail.mergeable, Some(true));
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.comments[0].body, "LGTM");

    forge
        .merge_pull_request("p/r", 10, MergeMethod::Squash)
        .unwrap();
    assert_eq!(http.request(3).method, Method::Patch);
    assert!(
        http.request(3)
            .body
            .as_deref()
            .unwrap()
            .contains("\"squash\"")
    );

    let issue = forge
        .create_issue(
            "p/r",
            &NewIssue {
                title: "Issue".into(),
                body: "D".into(),
                labels: vec!["bug".into()],
            },
        )
        .unwrap();
    assert_eq!(issue.number, 42);
    assert_eq!(http.request(4).method, Method::Post);
}

#[test]
fn legt_private_leere_repositories_an() {
    let repo = r#"{"full_name":"ada/app","private":true,"clone_url":"https://git.example.org/ada/app.git"}"#;
    let project = r#"{"path_with_namespace":"ada/app","visibility":"private","http_url_to_repo":"https://gitlab.com/ada/app.git"}"#;
    let base = || Some("https://git.example.org".to_string());
    for (kind, base, body, path, private) in [
        (
            ForgeKind::GitHub,
            None,
            repo,
            "/user/repos",
            "\"private\":true",
        ),
        (
            ForgeKind::Gitea,
            base(),
            repo,
            "/user/repos",
            "\"private\":true",
        ),
        (
            ForgeKind::GitLab,
            None,
            project,
            "/projects",
            "\"visibility\":\"private\"",
        ),
    ] {
        let http = FakeHttp::with(vec![(201, body)]);
        let account = Account::new(kind, base, "x");
        let created = client_for(&account, "tok", &http)
            .unwrap()
            .create_repo("app")
            .unwrap();
        assert_eq!(created.full_name, "ada/app");
        assert!(created.private && created.clone_url.ends_with("/ada/app.git"));
        let request = http.request(0);
        assert_eq!(request.method, Method::Post);
        assert!(request.url.ends_with(path));
        assert!(request.body.unwrap().contains(private));
    }
    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::Bitbucket, None, "bb").with_username("a@b.c");
    assert!(matches!(
        client_for(&account, "tok", &http)
            .unwrap()
            .create_repo("app"),
        Err(ForgeError::Unsupported(_))
    ));
}
