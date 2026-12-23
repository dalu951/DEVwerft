//! Neue Issues und Kommentare je Git-Dienst (ADR-0077). Die Antworten folgen den
//! dokumentierten API-Formaten.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{Account, ForgeError, ForgeKind, Since, client_for};

/// 23.12.2026, 08:00 UTC.
const SINCE: i64 = 1_798_012_800;

fn account(kind: ForgeKind) -> Account {
    let base = match kind {
        ForgeKind::GitHub | ForgeKind::GitLab | ForgeKind::Bitbucket => None,
        ForgeKind::AzureDevOps => Some("https://dev.azure.com/werft".into()),
        _ => Some("https://git.example.org".into()),
    };
    Account::new(kind, base, "a").with_username("ich@example.org")
}

#[test]
fn github_neue_issues_ohne_pull_requests() {
    let body = r#"[
      {"number": 9, "title": "PR", "user": {"login": "a"}, "pull_request": {"url": "x"}},
      {"number": 8, "title": "Issue", "body": "Text", "user": {"login": "b"}}
    ]"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let account = account(ForgeKind::GitHub);
    let forge = client_for(&account, "t", &http).unwrap();
    let list = forge.newest_issues("o/r", 100).unwrap().items;
    assert_eq!(list.iter().map(|i| i.number).collect::<Vec<_>>(), [8]);
    assert_eq!(
        http.request(0).url,
        "https://api.github.com/repos/o/r/issues?state=open&sort=created&direction=desc&per_page=100"
    );
}

#[test]
fn github_kommentare_seit_einem_zeitpunkt() {
    let body = r#"[
      {"id": 5, "body": "Hallo", "user": {"login": "b"}, "created_at": "2026-12-23T08:30:00Z",
       "html_url": "https://github.com/o/r/issues/8#issuecomment-5",
       "issue_url": "https://api.github.com/repos/o/r/issues/8"},
      {"id": 6, "body": null, "user": null}
    ]"#;
    let http = FakeHttp::with(vec![(200, body)]);
    let account = account(ForgeKind::GitHub);
    let forge = client_for(&account, "t", &http).unwrap();
    let list = forge
        .recent_comments("o/r", Since::at(SINCE), 100)
        .unwrap()
        .items;
    assert_eq!((list[0].id, list[0].on.as_str()), (5, "#8"));
    assert_eq!(list[0].author, "b");
    // Gelöschtes Konto.
    assert_eq!((list[1].author.as_str(), list[1].on.as_str()), ("", ""));
    assert_eq!(
        http.request(0).url,
        "https://api.github.com/repos/o/r/issues/comments?since=2026-12-23T08:00:00Z&sort=created&direction=asc&per_page=100"
    );
}

#[test]
fn gitea_neue_issues_und_kommentare() {
    let comments = r#"[
      {"id": 1, "body": "am PR", "user": {"login": "b"}, "issue_url": "",
       "pull_request_url": "https://git.example.org/o/r/pulls/4"}
    ]"#;
    let issues =
        r#"[{"number": 2, "title": "Issue", "user": {"login": "b"}, "pull_request": null}]"#;
    let http = FakeHttp::with(vec![(200, issues), (200, comments)]);
    let account = account(ForgeKind::Gitea);
    let forge = client_for(&account, "t", &http).unwrap();
    assert_eq!(forge.newest_issues("o/r", 50).unwrap().items[0].number, 2);
    let list = forge.recent_comments("o/r", Since::at(SINCE), 50).unwrap();
    assert_eq!(list.items[0].on, "#4");
    let base = "https://git.example.org/api/v1/repos/o/r/issues";
    assert_eq!(
        http.request(0).url,
        format!("{base}?state=open&type=issues&limit=50")
    );
    assert_eq!(
        http.request(1).url,
        format!("{base}/comments?since=2026-12-23T08:00:00Z&limit=50")
    );
}

#[test]
fn gitlab_kommentare_kommen_aus_den_ereignissen() {
    let events = r#"[
      {"id": 70, "action_name": "commented on", "note": {"id": 3, "body": "Hallo",
        "author": {"username": "b"}, "created_at": "2026-12-23T08:30:00.000Z", "system": false,
        "noteable_type": "Issue", "noteable_iid": 8}},
      {"id": 71, "note": {"id": 4, "body": "closed", "author": {"username": "b"}, "system": true}},
      {"id": 72, "note": {"id": 5, "body": "LGTM", "author": {"username": "c"},
        "noteable_type": "MergeRequest", "noteable_iid": 9}},
      {"id": 73}
    ]"#;
    let issues = r#"[{"iid": 8, "title": "Issue", "author": {"username": "b"}}]"#;
    let http = FakeHttp::with(vec![(200, issues), (200, events)]);
    let account = account(ForgeKind::GitLab);
    let forge = client_for(&account, "t", &http).unwrap();
    assert_eq!(forge.newest_issues("g/p", 100).unwrap().items[0].number, 8);
    let list = forge.recent_comments("g/p", Since::at(SINCE), 100).unwrap();
    let found: Vec<_> = list.items.iter().map(|c| (c.id, c.on.as_str())).collect();
    assert_eq!(found, [(3, "#8"), (5, "!9")]);
    let base = "https://gitlab.com/api/v4/projects/g%2Fp";
    assert_eq!(
        http.request(0).url,
        format!("{base}/issues?state=opened&order_by=created_at&sort=desc&per_page=100")
    );
    assert_eq!(
        http.request(1).url,
        format!("{base}/events?action=commented&sort=asc&after=2026-12-22&per_page=100")
    );
}

#[test]
fn azure_nennt_das_konto_statt_des_frei_waehlbaren_namens() {
    let found = r#"{"workItems": [{"id": 12}]}"#;
    let items = r#"{"value": [{"id": 12, "fields": {"System.Title": "Neu",
        "System.CreatedBy": {"displayName": "Ich", "uniqueName": "gast@example.org"}}}]}"#;
    let http = FakeHttp::with(vec![(200, found), (200, items)]);
    let account = account(ForgeKind::AzureDevOps);
    let forge = client_for(&account, "t", &http).unwrap();
    let list = forge.newest_issues("p/r", 100).unwrap().items;
    assert_eq!(list[0].number, 12);
    assert_eq!(list[0].author, "gast@example.org");
    let query = http.request(0).body.unwrap();
    assert!(query.contains("ORDER BY [System.Id] DESC"), "{query}");
}

#[test]
fn was_ein_dienst_nicht_kann_sagt_er() {
    let http = FakeHttp::default();
    let account = account(ForgeKind::Bitbucket);
    let forge = client_for(&account, "t", &http).unwrap();
    let issues = forge.newest_issues("o/r", 1).unwrap_err();
    assert!(matches!(issues, ForgeError::Unsupported("Neue Issues")));
    let comments = forge
        .recent_comments("o/r", Since::at(0), 1)
        .unwrap_err()
        .to_string();
    assert!(comments.starts_with("Neue Kommentare bietet dieser Dienst"));
}
