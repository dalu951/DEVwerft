//! Verhaltenstests für Triage und Releases bei Bitbucket Cloud und Azure DevOps
//! sowie für Bitbucket Data Center. Die Antworten folgen den dokumentierten API-Formaten.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{
    Account, ForgeError, ForgeKind, Method, NewPullRequest, NewRelease, PrState, client_for,
};

fn release() -> NewRelease {
    NewRelease {
        tag: "v1.2.0".into(),
        name: "v1.2.0".into(),
        body: "### Neue Funktionen".into(),
    }
}

fn bitbucket() -> Account {
    Account::new(ForgeKind::Bitbucket, None, "b").with_username("ich@example.org")
}

fn azure() -> Account {
    Account::new(
        ForgeKind::AzureDevOps,
        Some("https://dev.azure.com/firma".into()),
        "z",
    )
}

fn data_center() -> Account {
    Account::new(
        ForgeKind::BitbucketServer,
        Some("https://git.firma.de/bitbucket/".into()),
        "d",
    )
    .with_username("anna")
}

// ---------- Bitbucket Cloud ----------

const BB_PULLS: &str = r#"{"values": [
  {"id": 4, "title": "fix: Login", "description": "geht nicht", "state": "OPEN",
   "updated_on": "2026-11-01T10:00:00.000000+00:00", "comment_count": 3, "draft": false,
   "author": {"nickname": "anna"}, "source": {"branch": {"name": "fix/login"}},
   "destination": {"branch": {"name": "main"}},
   "links": {"html": {"href": "https://bitbucket.org/team/app/pull-requests/4"}}},
  {"id": 2, "title": "Aufräumen", "state": "OPEN", "updated_on": "2026-03-01T10:00:00+00:00",
   "author": {"display_name": "Bob"}, "source": {"branch": {"name": "x"}},
   "destination": {"branch": {"name": "main"}}}
]}"#;

#[test]
fn bitbucket_sortiert_offene_pull_requests_ohne_labels() {
    let http = FakeHttp::with(vec![(200, BB_PULLS)]);
    let forge = client_for(&bitbucket(), "t", &http).unwrap();

    let list = forge.list_open_issues("team/app").unwrap();

    assert!(!forge.supports_labels());
    assert_eq!(
        list.iter().map(|i| i.number).collect::<Vec<_>>(),
        vec![2, 4]
    );
    assert!(
        list.iter()
            .all(|i| i.is_pull_request && i.labels.is_empty())
    );
    assert_eq!(list[1].comments, 3);
    assert_eq!(list[1].body, "geht nicht");
    assert_eq!(list[0].author, "Bob");
    assert_eq!(
        http.request(0).url,
        "https://api.bitbucket.org/2.0/repositories/team/app/pullrequests?state=OPEN&sort=updated_on&pagelen=50"
    );
}

#[test]
fn bitbucket_kommentiert_und_lehnt_ab() {
    let http = FakeHttp::with(vec![(201, "{}"), (200, "{}")]);
    let forge = client_for(&bitbucket(), "t", &http).unwrap();

    forge
        .close_with_comment("team/app", 4, true, "Veraltet, danke!")
        .unwrap();

    let comment = http.request(0);
    assert_eq!(comment.method, Method::Post);
    assert!(
        comment
            .url
            .ends_with("/repositories/team/app/pullrequests/4/comments")
    );
    assert_eq!(
        comment.body.as_deref(),
        Some(r#"{"content":{"raw":"Veraltet, danke!"}}"#)
    );
    assert!(http.request(1).url.ends_with("/pullrequests/4/decline"));
    assert!(matches!(
        forge.close_with_comment("team/app", 1, false, ""),
        Err(ForgeError::Unsupported(_))
    ));
}

#[test]
fn bitbucket_verweist_beim_release_auf_den_tag() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"name": "v1.2.0", "links": {"html": {"href": "https://bitbucket.org/team/app/commits/tag/v1.2.0"}}}"#,
    )]);
    let forge = client_for(&bitbucket(), "t", &http).unwrap();

    let url = forge.create_release("team/app", &release()).unwrap();

    assert_eq!(url, "https://bitbucket.org/team/app/commits/tag/v1.2.0");
    assert_eq!(
        http.request(0).url,
        "https://api.bitbucket.org/2.0/repositories/team/app/refs/tags/v1.2.0"
    );

    let http = FakeHttp::with(vec![(404, r#"{"error": {"message": "nope"}}"#)]);
    let forge = client_for(&bitbucket(), "t", &http).unwrap();
    assert!(matches!(
        forge.create_release("team/app", &release()),
        Err(ForgeError::NotFound)
    ));
}

#[test]
fn bitbucket_cloud_lehnt_eigene_adresse_ab() {
    let http = FakeHttp::with(vec![]);
    let account = Account::new(
        ForgeKind::Bitbucket,
        Some("https://bb.firma.de".into()),
        "b",
    )
    .with_username("x@example.org");
    let err = client_for(&account, "t", &http).err().unwrap();
    assert!(err.to_string().contains("Data Center"));
}

// ---------- Azure DevOps ----------

const AZ_PULLS: &str = r#"{"value": [
  {"pullRequestId": 12, "title": "feat: Suche", "description": "neu", "status": "active",
   "isDraft": true, "creationDate": "2026-10-01T08:00:00Z",
   "labels": [{"name": "frontend", "active": true}, {"name": "alt", "active": false}],
   "createdBy": {"displayName": "Anna"}, "sourceRefName": "refs/heads/feat/suche",
   "targetRefName": "refs/heads/main",
   "repository": {"webUrl": "https://dev.azure.com/firma/Web/_git/shop"}}
]}"#;

const AZ_WIQL: &str = r#"{"workItems": [{"id": 7, "url": "x"}, {"id": 9, "url": "y"}]}"#;

const AZ_ITEMS: &str = r#"{"count": 2, "value": [
  {"id": 7, "fields": {"System.Title": "Absturz beim Start", "System.Description": "<div>Geht <b>nicht</b></div>",
    "System.CreatedBy": {"displayName": "Bob"}, "System.ChangedDate": "2026-05-01T00:00:00Z",
    "System.CommentCount": 2, "System.WorkItemType": "Bug"}},
  {"id": 9, "fields": {"System.Title": "Dunkles Design", "System.Tags": "ui; wunsch",
    "System.CreatedBy": {"displayName": "Cem"}, "System.ChangedDate": "2026-12-01T00:00:00Z",
    "System.WorkItemType": "User Story"}}
]}"#;

#[test]
fn azure_zeigt_work_items_und_aktive_pull_requests() {
    let http = FakeHttp::with(vec![(200, AZ_PULLS), (200, AZ_WIQL), (200, AZ_ITEMS)]);
    let forge = client_for(&azure(), "t", &http).unwrap();

    let list = forge.list_open_issues("Web/shop").unwrap();

    assert!(forge.supports_labels());
    assert_eq!(
        list.iter()
            .map(|i| (i.number, i.is_pull_request))
            .collect::<Vec<_>>(),
        vec![(7, false), (12, true), (9, false)]
    );
    assert_eq!(list[0].body, "Geht nicht");
    assert_eq!(list[0].author, "Bob");
    assert_eq!(list[0].comments, 2);
    assert_eq!(
        list[0].html_url,
        "https://dev.azure.com/firma/Web/_workitems/edit/7"
    );
    assert_eq!(list[1].labels, vec!["frontend".to_string()]);
    assert!(list[1].draft);
    assert_eq!(list[2].labels, vec!["ui".to_string(), "wunsch".to_string()]);

    assert!(
        http.request(0)
            .url
            .contains("/Web/_apis/git/repositories/shop/pullrequests?searchCriteria.status=active")
    );
    let wiql = http.request(1);
    assert_eq!(wiql.method, Method::Post);
    assert!(
        wiql.url
            .starts_with("https://dev.azure.com/firma/Web/_apis/wit/wiql?$top=100")
    );
    assert!(wiql.body.unwrap().contains("@project"));
    assert!(
        http.request(2)
            .url
            .contains("/_apis/wit/workitems?ids=7,9&fields=")
    );
}

#[test]
fn azure_ohne_offene_work_items_spart_die_zweite_abfrage() {
    let http = FakeHttp::with(vec![
        (200, r#"{"value": []}"#),
        (200, r#"{"workItems": []}"#),
    ]);
    let forge = client_for(&azure(), "t", &http).unwrap();
    assert!(forge.list_open_issues("Web/shop").unwrap().is_empty());
    assert_eq!(http.requests.borrow().len(), 2);
}

#[test]
fn azure_setzt_labels_an_pull_requests_und_tags_an_work_items() {
    let http = FakeHttp::with(vec![
        (200, r#"{"name": "bug"}"#),
        (200, r#"{"id": 7, "fields": {"System.Tags": "ui; Bug"}}"#),
        (200, "{}"),
    ]);
    let forge = client_for(&azure(), "t", &http).unwrap();

    forge
        .add_labels("Web/shop", 12, true, &["bug".into()])
        .unwrap();
    forge
        .add_labels("Web/shop", 7, false, &["bug".into(), "dringend".into()])
        .unwrap();

    let label = http.request(0);
    assert!(
        label
            .url
            .contains("/pullrequests/12/labels?api-version=7.1")
    );
    assert_eq!(label.body.as_deref(), Some(r#"{"name":"bug"}"#));
    assert!(
        http.request(1)
            .url
            .contains("/workitems/7?fields=System.Tags")
    );
    let patch = http.request(2);
    assert_eq!(patch.method, Method::Patch);
    assert!(
        patch
            .headers
            .iter()
            .any(|(k, v)| k == "Content-Type" && v == "application/json-patch+json")
    );
    assert_eq!(
        patch.body.as_deref(),
        Some(r#"[{"op":"add","path":"/fields/System.Tags","value":"ui; Bug; dringend"}]"#)
    );
}

#[test]
fn azure_gibt_pull_requests_auf_und_schliesst_work_items_im_passenden_zustand() {
    let http = FakeHttp::with(vec![
        (200, "{}"),
        (200, "{}"),
        (200, "{}"),
        (
            200,
            r#"{"id": 7, "fields": {"System.WorkItemType": "User Story"}}"#,
        ),
        (
            200,
            r#"{"value": [{"name": "New", "category": "Proposed"}, {"name": "Active", "category": "InProgress"},
                          {"name": "Closed", "category": "Completed"}, {"name": "Removed", "category": "Removed"}]}"#,
        ),
        (200, "{}"),
    ]);
    let forge = client_for(&azure(), "t", &http).unwrap();

    forge
        .close_with_comment("Web/shop", 12, true, "Veraltet")
        .unwrap();
    let thread = http.request(0);
    assert!(thread.url.contains("/pullrequests/12/threads"));
    assert!(thread.body.unwrap().contains(r#""content":"Veraltet""#));
    let abandon = http.request(1);
    assert_eq!(abandon.method, Method::Patch);
    assert_eq!(abandon.body.as_deref(), Some(r#"{"status":"abandoned"}"#));

    forge
        .close_with_comment("Web/shop", 7, false, "Erledigt")
        .unwrap();
    assert!(
        http.request(2)
            .url
            .contains("/_apis/wit/workItems/7/comments")
    );
    assert!(
        http.request(4)
            .url
            .contains("/_apis/wit/workitemtypes/User%20Story/states")
    );
    assert_eq!(
        http.request(5).body.as_deref(),
        Some(r#"[{"op":"add","path":"/fields/System.State","value":"Closed"}]"#)
    );
}

#[test]
fn azure_prueft_den_tag_und_verlinkt_ihn() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"value": [{"name": "refs/tags/v1.2.0", "objectId": "abc"}], "count": 1}"#,
    )]);
    let forge = client_for(&azure(), "t", &http).unwrap();

    let url = forge.create_release("Web/shop", &release()).unwrap();

    assert_eq!(
        url,
        "https://dev.azure.com/firma/Web/_git/shop?version=GTv1.2.0"
    );
    assert!(http.request(0).url.contains("/refs?filter=tags/v1.2.0"));

    // Ein Tag „v1.2.0-rc1“ passt zum Filter, ist aber nicht der gesuchte.
    let http = FakeHttp::with(vec![(
        200,
        r#"{"value": [{"name": "refs/tags/v1.2.0-rc1"}]}"#,
    )]);
    let forge = client_for(&azure(), "t", &http).unwrap();
    assert!(matches!(
        forge.create_release("Web/shop", &release()),
        Err(ForgeError::NotFound)
    ));
}

// ---------- Bitbucket Data Center ----------

const DC_PULL: &str = r#"{"id": 5, "version": 3, "title": "feat: Export", "description": "CSV",
  "state": "OPEN", "draft": false, "author": {"user": {"name": "anna", "displayName": "Anna"}},
  "fromRef": {"id": "refs/heads/feat/export", "displayId": "feat/export", "latestCommit": "abc5"},
  "toRef": {"id": "refs/heads/main", "displayId": "main"},
  "updatedDate": 1767225600000, "properties": {"commentCount": 4},
  "links": {"self": [{"href": "https://git.firma.de/bitbucket/projects/WEB/repos/shop/pull-requests/5"}]}}"#;

#[test]
fn data_center_meldet_an_und_listet_repositories() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"name": "anna", "slug": "anna", "displayName": "Anna Beispiel"}"#,
        ),
        (
            200,
            r#"{"values": [{"slug": "shop", "name": "Shop", "public": false, "project": {"key": "WEB"},
              "links": {"clone": [{"href": "ssh://git@git.firma.de:7999/web/shop.git", "name": "ssh"},
                                  {"href": "https://git.firma.de/bitbucket/scm/web/shop.git", "name": "http"}],
                        "self": [{"href": "https://git.firma.de/bitbucket/projects/WEB/repos/shop/browse"}]}}],
              "isLastPage": true}"#,
        ),
    ]);
    let forge = client_for(&data_center(), "geheim", &http).unwrap();

    let user = forge.current_user().unwrap();
    assert_eq!(user.login, "anna");
    assert_eq!(user.name.as_deref(), Some("Anna Beispiel"));
    let login = http.request(0);
    assert_eq!(
        login.url,
        "https://git.firma.de/bitbucket/rest/api/latest/users/anna"
    );
    assert!(
        login
            .headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer geheim")
    );

    let repos = forge.list_repos().unwrap();
    assert_eq!(repos[0].full_name, "WEB/shop");
    assert!(repos[0].private);
    assert_eq!(
        repos[0].clone_url,
        "https://git.firma.de/bitbucket/scm/web/shop.git"
    );
}

#[test]
fn data_center_listet_und_erstellt_pull_requests() {
    let list = format!(r#"{{"values": [{DC_PULL}]}}"#);
    let http = FakeHttp::with(vec![(200, &list), (201, DC_PULL)]);
    let forge = client_for(&data_center(), "t", &http).unwrap();

    let prs = forge.list_pull_requests("WEB/shop", PrState::Open).unwrap();
    assert_eq!(prs[0].head, "feat/export");
    assert_eq!(prs[0].sha.as_deref(), Some("abc5"));
    assert_eq!(prs[0].author, "anna");
    assert!(
        http.request(0)
            .url
            .ends_with("/projects/WEB/repos/shop/pull-requests?state=OPEN&limit=100")
    );

    let pr = forge
        .create_pull_request(
            "WEB/shop",
            &NewPullRequest {
                title: "feat: Export".into(),
                head: "feat/export".into(),
                base: "main".into(),
                body: "CSV".into(),
            },
        )
        .unwrap();
    assert_eq!(pr.number, 5);
    let body = http.request(1).body.unwrap();
    assert!(body.contains(r#""fromRef":{"id":"refs/heads/feat/export","repository":{"project":{"key":"WEB"},"slug":"shop"}}"#));
}

#[test]
fn data_center_triage_schliesst_mit_version() {
    let list = format!(r#"{{"values": [{DC_PULL}]}}"#);
    let http = FakeHttp::with(vec![(200, &list), (201, "{}"), (200, DC_PULL), (200, "{}")]);
    let forge = client_for(&data_center(), "t", &http).unwrap();

    let items = forge.list_open_issues("WEB/shop").unwrap();
    assert!(!forge.supports_labels());
    assert_eq!(items[0].updated_at, "2026-01-01T00:00:00Z");
    assert_eq!(items[0].comments, 4);

    forge
        .close_with_comment("WEB/shop", 5, true, "Danke")
        .unwrap();
    assert_eq!(http.request(1).body.as_deref(), Some(r#"{"text":"Danke"}"#));
    assert!(
        http.request(3)
            .url
            .ends_with("/pull-requests/5/decline?version=3")
    );
    assert!(matches!(
        forge.add_labels("WEB/shop", 5, true, &["bug".into()]),
        Err(ForgeError::Unsupported(_))
    ));
}

#[test]
fn data_center_verweist_beim_release_auf_den_tag() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"id": "refs/tags/v1.2.0", "displayId": "v1.2.0"}"#,
    )]);
    let forge = client_for(&data_center(), "t", &http).unwrap();

    let url = forge.create_release("~anna/notizen", &release()).unwrap();

    assert_eq!(
        url,
        "https://git.firma.de/bitbucket/projects/~anna/repos/notizen/browse?at=refs%2Ftags%2Fv1.2.0"
    );
    assert!(
        http.request(0)
            .url
            .ends_with("/rest/api/latest/projects/~anna/repos/notizen/tags/v1.2.0")
    );
}

#[test]
fn data_center_braucht_adresse_und_benutzer_und_prueft_namen() {
    let http = FakeHttp::with(vec![]);
    let no_base = Account::new(ForgeKind::BitbucketServer, None, "d").with_username("a");
    assert!(client_for(&no_base, "t", &http).is_err());
    let no_user = Account::new(
        ForgeKind::BitbucketServer,
        Some("https://git.firma.de".into()),
        "d",
    );
    assert!(client_for(&no_user, "t", &http).is_err());

    let forge = client_for(&data_center(), "t", &http).unwrap();
    for bad in ["WEB", "WEB/../x", "W EB/shop", "WEB/sh?op"] {
        assert!(matches!(
            forge.list_open_issues(bad),
            Err(ForgeError::InvalidConfig(_))
        ));
    }
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn titel_und_beschreibung_lassen_sich_lesen_und_ersetzen() {
    let github = r#"{"number": 7, "title": "Alt", "body": "Text", "html_url": "u", "state": "open",
        "head": {"ref": "b", "sha": "s"}, "base": {"ref": "main"}, "user": {"login": "a"}}"#;
    let gitlab = r#"{"iid": 7, "title": "Alt", "description": "Text", "web_url": "u", "state": "opened",
        "source_branch": "b", "target_branch": "main", "author": {"username": "a"}}"#;
    let devops = r#"{"pullRequestId": 7, "title": "Alt", "description": "Text", "status": "active",
        "sourceRefName": "refs/heads/b", "targetRefName": "refs/heads/main",
        "createdBy": {"displayName": "a"}}"#;
    let cases = [
        (
            Account::new(ForgeKind::GitHub, None, "a"),
            "o/r",
            github,
            (Method::Patch, "/repos/o/r/pulls/7", "body"),
        ),
        (
            Account::new(ForgeKind::GitLab, None, "a"),
            "o/r",
            gitlab,
            (
                Method::Put,
                "/projects/o%2Fr/merge_requests/7",
                "description",
            ),
        ),
        (
            azure(),
            "Web/shop",
            devops,
            (Method::Patch, "/pullrequests/7?", "description"),
        ),
    ];
    for (account, repo, answer, (method, path, field)) in cases {
        let http = FakeHttp::with(vec![(200, answer), (200, "{}")]);
        let forge = client_for(&account, "t", &http).unwrap();

        let old = forge.pull_text(repo, 7).unwrap();
        forge.rewrite_pull(repo, 7, "Neu", "Mehr").unwrap();

        assert_eq!(old, ("Alt".to_string(), "Text".to_string()));
        let sent = http.request(1);
        assert_eq!(sent.method, method);
        assert!(sent.url.contains(path), "{}", sent.url);
        let body: serde_json::Value = serde_json::from_str(&sent.body.unwrap()).unwrap();
        assert_eq!(body, serde_json::json!({ "title": "Neu", field: "Mehr" }));
    }
}

#[test]
fn bitbucket_aendert_keine_beschreibungen() {
    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::Bitbucket, None, "b").with_username("ich@example.org");
    let forge = client_for(&account, "t", &http).unwrap();

    assert!(matches!(
        forge.rewrite_pull("o/r", 7, "Neu", "Mehr"),
        Err(ForgeError::Unsupported(_))
    ));
}
