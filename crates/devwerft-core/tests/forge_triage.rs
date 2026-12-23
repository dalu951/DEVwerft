//! Verhaltenstests für Issues, Labels und Schließen bei GitHub, Gitea und GitLab.
//! Die Antworten folgen den dokumentierten API-Formaten.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{Account, ForgeError, ForgeKind, Method, client_for};

const GITHUB_ISSUES: &str = r#"[
  {"number": 7, "title": "feat: Suche", "body": null, "labels": [], "user": {"login": "anna"},
   "updated_at": "2026-12-01T10:00:00Z", "comments": 2, "draft": true,
   "pull_request": {"url": "x"}, "html_url": "https://github.com/o/r/pull/7"},
  {"number": 3, "title": "Absturz beim Start", "body": "Geht nicht", "labels": [{"name": "bug"}],
   "user": {"login": "bob"}, "updated_at": "2026-06-01T10:00:00Z", "comments": 0,
   "html_url": "https://github.com/o/r/issues/3"}
]"#;

#[test]
fn github_liefert_issues_und_prs_aelteste_zuerst() {
    let http = FakeHttp::with(vec![(200, GITHUB_ISSUES)]);
    let forge = client_for(&Account::new(ForgeKind::GitHub, None, "a"), "t", &http).unwrap();

    let list = forge.list_open_issues("o/r").unwrap();

    assert_eq!(list.len(), 2);
    assert_eq!(list[0].number, 3);
    assert_eq!(list[0].labels, vec!["bug".to_string()]);
    assert!(!list[0].is_pull_request);
    assert!(list[1].is_pull_request && list[1].draft);
    assert_eq!(list[1].body, "");
    assert_eq!(
        http.request(0).url,
        "https://api.github.com/repos/o/r/issues?state=open&sort=updated&direction=asc&per_page=100"
    );
}

#[test]
fn github_labels_und_schliessen() {
    let http = FakeHttp::with(vec![(200, "[]"), (201, "{}"), (200, "{}")]);
    let forge = client_for(&Account::new(ForgeKind::GitHub, None, "a"), "t", &http).unwrap();

    forge.add_labels("o/r", 3, false, &["bug".into()]).unwrap();
    forge.close_with_comment("o/r", 7, true, "Danke!").unwrap();

    let labels = http.request(0);
    assert_eq!(labels.method, Method::Post);
    assert!(labels.url.ends_with("/repos/o/r/issues/3/labels"));
    assert_eq!(labels.body.as_deref(), Some(r#"{"labels":["bug"]}"#));
    assert!(
        http.request(1)
            .url
            .ends_with("/repos/o/r/issues/7/comments")
    );
    let close = http.request(2);
    assert_eq!(close.method, Method::Patch);
    assert!(close.url.ends_with("/repos/o/r/issues/7"));
    assert_eq!(close.body.as_deref(), Some(r#"{"state":"closed"}"#));
}

#[test]
fn gitea_schliesst_pull_requests_ueber_pulls() {
    let http = FakeHttp::with(vec![(200, "{}")]);
    let account = Account::new(
        ForgeKind::Gitea,
        Some("https://git.example.org".into()),
        "g",
    );
    let forge = client_for(&account, "t", &http).unwrap();

    forge.close_with_comment("o/r", 5, true, "").unwrap();

    assert_eq!(http.requests.borrow().len(), 1);
    assert_eq!(
        http.request(0).url,
        "https://git.example.org/api/v1/repos/o/r/pulls/5"
    );
}

#[test]
fn gitlab_verbindet_issues_und_merge_requests() {
    let issues = r#"[{"iid": 4, "title": "Frage zu CI?", "description": "", "labels": [],
        "author": {"username": "c"}, "updated_at": "2026-05-01T00:00:00Z", "user_notes_count": 1,
        "web_url": "https://gitlab.com/g/p/-/issues/4"}]"#;
    let merges = r#"[{"iid": 9, "title": "fix: Login", "description": "x", "labels": ["bug"],
        "author": {"username": "d"}, "updated_at": "2026-04-01T00:00:00Z", "user_notes_count": 0,
        "draft": false, "web_url": "https://gitlab.com/g/p/-/merge_requests/9"}]"#;
    let http = FakeHttp::with(vec![
        (200, issues),
        (200, merges),
        (200, "{}"),
        (201, "{}"),
        (200, "{}"),
    ]);
    let forge = client_for(&Account::new(ForgeKind::GitLab, None, "l"), "t", &http).unwrap();

    let list = forge.list_open_issues("g/p").unwrap();
    assert_eq!(
        list.iter().map(|i| i.number).collect::<Vec<_>>(),
        vec![9, 4]
    );
    assert!(list[0].is_pull_request);
    assert!(
        http.request(0)
            .url
            .contains("/projects/g%2Fp/issues?state=opened")
    );

    forge
        .add_labels("g/p", 4, false, &["question".into(), "ci".into()])
        .unwrap();
    let put = http.request(2);
    assert_eq!(put.method, Method::Put);
    assert!(put.url.ends_with("/projects/g%2Fp/issues/4"));
    assert_eq!(put.body.as_deref(), Some(r#"{"add_labels":"question,ci"}"#));

    forge
        .close_with_comment("g/p", 9, true, "Veraltet")
        .unwrap();
    assert!(http.request(3).url.ends_with("/merge_requests/9/notes"));
    assert_eq!(
        http.request(4).body.as_deref(),
        Some(r#"{"state_event":"close"}"#)
    );
}

#[test]
fn andere_dienste_sagen_klar_was_fehlt() {
    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::Bitbucket, None, "b").with_username("ich@example.org");
    let forge = client_for(&account, "t", &http).unwrap();
    // Bitbucket kennt keine Labels und seit 2026 keine Issues mehr.
    assert!(matches!(
        forge.add_labels("o/r", 1, true, &["bug".into()]),
        Err(ForgeError::Unsupported(_))
    ));
    assert!(matches!(
        forge.close_with_comment("o/r", 1, false, ""),
        Err(ForgeError::Unsupported(_))
    ));
    assert!(http.requests.borrow().is_empty());
}
