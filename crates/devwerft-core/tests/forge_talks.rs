//! Gespräche in Pull Requests je Git-Dienst (ADR-0088). Die Antworten folgen
//! den dokumentierten API-Formaten.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{
    Account, Forge, ForgeError, ForgeKind, InlineComment, LineComment, Method, Spot, Talk,
    client_for,
};
use devwerft_core::talks::place;
use serde_json::{Value, json};

const HEAD: &str = "1111111111111111111111111111111111111111";
const BASE: &str = "2222222222222222222222222222222222222222";

/// Zeile 5 ist neu, Zeile 6 stand vorher als Zeile 5 dort, die Datei hieß anders.
const DIFF: &str = "--- a/src/alt.rs
+++ b/src/suche.rs
@@ -4,3 +4,4 @@
 vier
+fünf
 sechs
 sieben
";

fn account(kind: ForgeKind) -> Account {
    let base = match kind {
        ForgeKind::GitHub | ForgeKind::GitLab | ForgeKind::Bitbucket => None,
        ForgeKind::AzureDevOps => Some("https://dev.azure.com/werft".into()),
        _ => Some("https://git.example.org".into()),
    };
    Account::new(kind, base, "a").with_username("ich")
}

fn with<T>(kind: ForgeKind, http: &FakeHttp, work: impl FnOnce(&dyn Forge) -> T) -> T {
    work(client_for(&account(kind), "t", http).unwrap().as_ref())
}

fn body(http: &FakeHttp, index: usize) -> Value {
    serde_json::from_str(http.request(index).body.as_deref().unwrap()).unwrap()
}

fn target(http: &FakeHttp, index: usize) -> (Method, String) {
    let request = http.request(index);
    (request.method, request.url)
}

/// Ein Befund an der neuen Zeile 5, einer an der unveränderten Zeile 6 und
/// einer, den der Diff nicht zeigt.
fn findings() -> Vec<LineComment> {
    let finding = |line| InlineComment {
        path: "src/suche.rs".into(),
        line,
        body: format!("Zu Zeile {line}"),
    };
    let placed = place(DIFF, &[finding(5), finding(6), finding(99)]);
    assert_eq!(placed.len(), 2);
    placed
}

fn post(kind: ForgeKind, http: &FakeHttp) -> Result<usize, ForgeError> {
    with(kind, http, |f| {
        f.post_review("o/r", 3, HEAD, "Übersicht", &findings())
    })
}

fn spot(path: &str, line: u32, old: bool) -> Option<Spot> {
    Some(Spot {
        path: path.into(),
        line: Some(line),
        old,
    })
}

fn talk(id: &str) -> Talk {
    Talk {
        id: id.into(),
        spot: spot("src/suche.rs", 5, false),
        resolved: false,
        can_resolve: true,
        outdated: false,
        comments: Vec::new(),
        url: None,
    }
}

// --- Kommentare an die richtige Zeile ---

#[test]
fn github_schreibt_alles_in_einem_review() {
    let http = FakeHttp::with(vec![(200, "{}")]);
    assert_eq!(post(ForgeKind::GitHub, &http).unwrap(), 2);
    let sent = body(&http, 0);
    assert_eq!(
        http.request(0).url,
        "https://api.github.com/repos/o/r/pulls/3/reviews"
    );
    assert_eq!(sent["commit_id"], HEAD);
    assert_eq!(sent["body"], "Übersicht");
    assert_eq!(
        sent["comments"][0],
        json!({ "path": "src/suche.rs", "line": 5, "side": "RIGHT", "body": "Zu Zeile 5" })
    );
}

#[test]
fn gitea_nennt_die_zeile_im_neuen_stand() {
    let http = FakeHttp::with(vec![(200, "{}")]);
    assert_eq!(post(ForgeKind::Gitea, &http).unwrap(), 2);
    let sent = body(&http, 0);
    assert_eq!(
        (&sent["event"], &sent["commit_id"]),
        (&json!("COMMENT"), &json!(HEAD))
    );
    assert_eq!(
        sent["comments"][1],
        json!({ "path": "src/suche.rs", "new_position": 6, "old_position": 0, "body": "Zu Zeile 6" })
    );
}

#[test]
fn abgelehntes_review_wird_ein_kommentar_ein_netzfehler_nicht() {
    let http = FakeHttp::with(vec![(422, r#"{"message":"line"}"#), (201, "{}")]);
    assert_eq!(post(ForgeKind::GitHub, &http).unwrap(), 0);
    assert!(http.request(1).url.ends_with("/issues/3/comments"));
    // Ob das Review ankam, ist offen. Noch einmal senden hieße doppelt.
    let http = FakeHttp::with(vec![]);
    assert!(post(ForgeKind::GitHub, &http).is_err());
    assert_eq!(http.requests.borrow().len(), 1);
}

#[test]
fn gitlab_nennt_bei_unveraenderten_zeilen_beide_nummern() {
    let refs = json!({ "diff_refs": { "base_sha": BASE, "start_sha": BASE, "head_sha": HEAD } });
    let http = FakeHttp::with(vec![
        (201, "{}"),
        (200, &refs.to_string()),
        (201, "{}"),
        (201, "{}"),
    ]);
    assert_eq!(post(ForgeKind::GitLab, &http).unwrap(), 2);
    let mr = "https://gitlab.com/api/v4/projects/o%2Fr/merge_requests/3";
    assert_eq!(http.request(0).url, format!("{mr}/notes"));
    assert_eq!(http.request(2).url, format!("{mr}/discussions"));
    assert_eq!(
        body(&http, 2)["position"],
        json!({
            "position_type": "text", "base_sha": BASE, "start_sha": BASE, "head_sha": HEAD,
            "old_path": "src/alt.rs", "new_path": "src/suche.rs", "new_line": 5,
        })
    );
    let kept = &body(&http, 3)["position"];
    assert_eq!(
        (&kept["new_line"], &kept["old_line"]),
        (&json!(6), &json!(5))
    );
}

#[test]
fn bitbucket_cloud_nennt_die_zeile_im_neuen_stand() {
    let pr = json!({ "source": { "commit": { "hash": &HEAD[..12] } } }).to_string();
    let http = FakeHttp::with(vec![(201, "{}"), (200, &pr), (201, "{}"), (400, "{}")]);
    // Die abgelehnte Zeile steht weiterhin in der Übersicht.
    assert_eq!(post(ForgeKind::Bitbucket, &http).unwrap(), 1);
    assert_eq!(
        body(&http, 2),
        json!({ "content": { "raw": "Zu Zeile 5" }, "inline": { "path": "src/suche.rs", "to": 5 } })
    );
}

#[test]
fn bitbucket_data_center_unterscheidet_neue_und_unveraenderte_zeilen() {
    let pr = json!({ "fromRef": { "latestCommit": HEAD } }).to_string();
    let http = FakeHttp::with(vec![(201, "{}"), (200, &pr), (201, "{}"), (201, "{}")]);
    assert_eq!(post(ForgeKind::BitbucketServer, &http).unwrap(), 2);
    assert_eq!(
        body(&http, 2)["anchor"],
        json!({
            "path": "src/suche.rs", "srcPath": "src/alt.rs", "line": 5,
            "lineType": "ADDED", "fileType": "TO", "diffType": "EFFECTIVE",
        })
    );
    assert_eq!(body(&http, 3)["anchor"]["lineType"], "CONTEXT");
}

#[test]
fn azure_nennt_iteration_und_datei() {
    let iterations = json!({ "value": [
        { "id": 1, "sourceRefCommit": { "commitId": BASE } },
        { "id": 2, "sourceRefCommit": { "commitId": HEAD } },
    ]});
    let first = json!({ "changeEntries": [
        { "changeTrackingId": 1, "item": { "path": "/a.rs" } }], "nextSkip": 1 });
    let second = json!({ "changeEntries": [
        { "changeTrackingId": 7, "item": { "path": "/src/suche.rs" } }], "nextSkip": 0 });
    let http = FakeHttp::with(vec![
        (200, "{}"),
        (200, &iterations.to_string()),
        (200, &first.to_string()),
        (200, &second.to_string()),
        (200, "{}"),
        (200, "{}"),
    ]);
    assert_eq!(post(ForgeKind::AzureDevOps, &http).unwrap(), 2);
    let sent = body(&http, 4);
    assert_eq!(
        sent["threadContext"],
        json!({
            "filePath": "/src/suche.rs",
            "rightFileStart": { "line": 5, "offset": 1 },
            "rightFileEnd": { "line": 5, "offset": 1 },
        })
    );
    assert_eq!(
        sent["pullRequestThreadContext"],
        json!({
            "changeTrackingId": 7,
            "iterationContext": { "firstComparingIteration": 1, "secondComparingIteration": 2 },
        })
    );
}

#[test]
fn hat_sich_der_pull_request_bewegt_bleibt_es_bei_der_uebersicht() {
    let cases = [
        (
            ForgeKind::GitLab,
            json!({ "diff_refs": { "head_sha": BASE } }),
        ),
        (
            ForgeKind::Bitbucket,
            json!({ "source": { "commit": { "hash": &BASE[..12] } } }),
        ),
        (
            ForgeKind::BitbucketServer,
            json!({ "fromRef": { "latestCommit": BASE } }),
        ),
        (
            ForgeKind::AzureDevOps,
            json!({ "value": [{ "id": 1, "sourceRefCommit": { "commitId": BASE } }] }),
        ),
    ];
    for (kind, now) in cases {
        let http = FakeHttp::with(vec![(201, "{}"), (200, &now.to_string())]);
        assert_eq!(post(kind, &http).unwrap(), 0, "{kind:?}");
        assert_eq!(http.requests.borrow().len(), 2, "{kind:?}");
    }
}

#[test]
fn ohne_zeilen_entsteht_nur_die_uebersicht() {
    for kind in [
        ForgeKind::GitHub,
        ForgeKind::Gitea,
        ForgeKind::GitLab,
        ForgeKind::Bitbucket,
        ForgeKind::BitbucketServer,
        ForgeKind::AzureDevOps,
    ] {
        let http = FakeHttp::with(vec![(201, "{}")]);
        let placed = with(kind, &http, |f| f.post_review("o/r", 3, HEAD, "Text", &[]));
        assert_eq!(placed.unwrap(), 0);
        assert_eq!(http.requests.borrow().len(), 1);
    }
}

// --- Lesen, antworten, auflösen ---

#[test]
fn github_gespraeche() {
    let notes = json!({ "data": { "repository": { "pullRequest": {
        "comments": { "pageInfo": { "hasPreviousPage": false }, "nodes": [
            { "databaseId": 1, "body": "Vorschau fertig", "createdAt": "2026-12-24T08:00:00Z",
              "url": "https://github.com/c1", "viewerDidAuthor": false,
              "author": { "__typename": "Bot", "login": "netlify" } },
            { "databaseId": 2, "body": "weg", "isMinimized": true, "author": null } ] },
        "reviews": { "pageInfo": { "hasPreviousPage": true }, "nodes": [
            { "databaseId": 3, "body": "", "author": { "login": "kim" } } ] },
    }}}});
    let thread = |id: &str, resolved: bool, first: u64| {
        json!({ "id": id, "isResolved": resolved, "viewerCanResolve": !resolved, "isOutdated": resolved,
            "path": "src/suche.rs", "line": if resolved { Value::Null } else { json!(5) },
            "originalLine": 4, "diffSide": "RIGHT",
            "comments": { "pageInfo": { "hasNextPage": false }, "nodes": [
                { "databaseId": first, "body": "Fehlt hier ein Test?", "createdAt": "x", "url": "https://github.com/c",
                  "viewerDidAuthor": false, "author": { "__typename": "User", "login": "kim" } },
                { "databaseId": first + 1, "body": "Kommt.", "viewerDidAuthor": true, "author": { "login": "ich" } } ] } })
    };
    let page = |more: bool, node: Value| {
        json!({ "data": { "repository": { "pullRequest": { "reviewThreads": {
            "pageInfo": { "hasNextPage": more, "endCursor": "Y3" }, "nodes": [node] } } } } })
        .to_string()
    };
    let http = FakeHttp::with(vec![
        (200, &notes.to_string()),
        (200, &page(true, thread("T1", false, 10))),
        (200, &page(false, thread("T2", true, 20))),
    ]);
    let list = with(ForgeKind::GitHub, &http, |f| f.load_talks("o/r", 3, 100)).unwrap();
    // Ältere Reviews wurden nicht geladen.
    assert!(list.truncated);
    let ids: Vec<_> = list.items.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["comments:1", "thread:T1:10", "thread:T2:20"]);
    assert_eq!(list.items[0].comments[0].author, "netlify[bot]");
    assert!(!list.items[0].can_resolve);
    let open = &list.items[1];
    assert_eq!(open.spot, spot("src/suche.rs", 5, false));
    assert!(open.can_resolve && !open.resolved);
    assert!(!open.comments[0].mine && open.comments[1].mine);
    assert!(list.items[2].resolved && list.items[2].outdated);
    assert_eq!(list.items[2].spot, spot("src/suche.rs", 4, false));
    assert_eq!(http.request(0).url, "https://api.github.com/graphql");
    assert_eq!(body(&http, 2)["variables"]["after"], "Y3");
}

#[test]
fn github_antwortet_im_faden_und_loest_ihn_auf() {
    let http = FakeHttp::with(vec![
        (201, "{}"),
        (
            200,
            r#"{"data":{"resolveReviewThread":{"thread":{"id":"T1"}}}}"#,
        ),
        (201, "{}"),
        (200, r#"{"errors":[{"type":"FORBIDDEN","message":"nein"}]}"#),
    ]);
    with(ForgeKind::GitHub, &http, |f| {
        let thread = talk("thread:T1:10");
        f.reply_to_talk("o/r", 3, &thread, "Erledigt.").unwrap();
        f.resolve_talk("o/r", 3, &thread).unwrap();
        // Allgemeine Kommentare haben keinen Faden.
        let note = talk("comments:1");
        f.reply_to_talk("o/r", 3, &note, "Danke.").unwrap();
        assert!(matches!(
            f.resolve_talk("o/r", 3, &note),
            Err(ForgeError::Unsupported(_))
        ));
        let refused = f.resolve_talk("o/r", 3, &thread);
        assert!(refused.unwrap_err().to_string().contains("nein"));
    });
    assert!(
        http.request(0)
            .url
            .ends_with("/pulls/3/comments/10/replies")
    );
    assert_eq!(body(&http, 1)["variables"], json!({ "id": "T1" }));
    assert!(http.request(2).url.ends_with("/issues/3/comments"));
    assert!(
        body(&http, 2)["body"]
            .as_str()
            .unwrap()
            .ends_with("\n\nDanke.")
    );
}

#[test]
fn github_enterprise_hat_graphql_neben_der_rest_api() {
    let http = FakeHttp::with(vec![(200, "{}")]);
    let account = Account::new(
        ForgeKind::GitHub,
        Some("https://ghe.example.org".into()),
        "a",
    );
    let forge = client_for(&account, "t", &http).unwrap();
    forge.resolve_talk("o/r", 3, &talk("thread:T1:10")).unwrap();
    assert_eq!(http.request(0).url, "https://ghe.example.org/api/graphql");
}

#[test]
fn gitea_fasst_kommentare_derselben_zeile_zusammen() {
    let reviews = json!([
        { "id": 8, "state": "COMMENT", "body": "Fast fertig", "comments_count": 3,
          "submitted_at": "2026-12-24T08:00:00Z", "user": { "login": "kim" } },
        { "id": 9, "state": "PENDING", "body": "Entwurf", "user": { "login": "ich" } },
    ]);
    let user = |login: &str| json!({ "login": login });
    let comments = json!([
        { "id": 20, "path": "src/suche.rs", "position": 5, "original_position": 0, "body": "Test?", "user": user("kim"), "resolver": null },
        { "id": 21, "path": "src/suche.rs", "position": 5, "original_position": 0, "body": "Kommt", "user": user("ich"), "resolver": null },
        { "id": 22, "path": "src/alt.rs", "position": 0, "original_position": 9, "body": "Warum weg?", "user": user("kim"), "resolver": user("kim") },
    ]);
    let http = FakeHttp::with(vec![
        (200, r#"{"login":"ich"}"#),
        (
            200,
            r#"[{"id":1,"body":"Allgemein","user":{"login":"kim"}}]"#,
        ),
        (200, &reviews.to_string()),
        (200, &comments.to_string()),
        (201, "{}"),
        (204, ""),
        (404, "{}"),
        (201, "{}"),
        (404, "{}"),
    ]);
    with(ForgeKind::Gitea, &http, |f| {
        let list = f.load_talks("o/r", 3, 100).unwrap().items;
        let ids: Vec<_> = list.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            ["comments:1", "reviews:8", "thread:8:20", "thread:8:22"]
        );
        assert_eq!(list[1].comments[0].created_at, "2026-12-24T08:00:00Z");
        assert_eq!(list[2].spot, spot("src/suche.rs", 5, false));
        assert_eq!(list[2].comments.len(), 2);
        assert!(list[2].comments[1].mine);
        assert_eq!(list[3].spot, spot("src/alt.rs", 9, true));
        assert!(list[3].resolved);
        f.reply_to_talk("o/r", 3, &list[2], "Erledigt.").unwrap();
        f.resolve_talk("o/r", 3, &list[2]).unwrap();
        // Ältere Versionen kennen beides nicht.
        f.reply_to_talk("o/r", 3, &list[2], "Erledigt.").unwrap();
        assert!(matches!(
            f.resolve_talk("o/r", 3, &list[2]),
            Err(ForgeError::Unsupported(_))
        ));
    });
    let base = "https://git.example.org/api/v1/repos/o/r";
    assert_eq!(
        http.request(4).url,
        format!("{base}/pulls/3/comments/20/replies")
    );
    assert_eq!(
        http.request(5).url,
        format!("{base}/pulls/comments/20/resolve")
    );
    assert_eq!(http.request(7).url, format!("{base}/issues/3/comments"));
    assert_eq!(
        body(&http, 7)["body"],
        "> `src/suche.rs:5` Test?\n\nErledigt."
    );
}

#[test]
fn gitlab_gespraeche() {
    let note = |id: u64, who: &str, more: Value| {
        let mut note = json!({ "id": id, "body": "Text", "author": { "username": who },
            "created_at": "2026-12-24T08:00:00Z", "system": false, "resolvable": true, "resolved": false });
        note.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        note
    };
    let list = json!([
        { "id": "a1", "individual_note": false, "notes": [
            note(1, "kim", json!({ "position": { "position_type": "text", "old_path": "src/alt.rs", "new_path": "src/suche.rs", "old_line": null, "new_line": 5 } })),
            note(2, "ich", json!({})) ] },
        { "id": "b2", "individual_note": true, "notes": [note(3, "kim", json!({ "system": true }))] },
        { "id": "c3", "notes": [
            note(4, "kim", json!({ "resolved": true, "position": { "position_type": "text", "old_path": "src/alt.rs", "new_path": "src/suche.rs", "old_line": 9, "new_line": null } }))] },
        { "id": "d4", "individual_note": true, "notes": [note(5, "kim", json!({ "resolvable": false }))] },
    ]);
    let http = FakeHttp::with(vec![
        (200, r#"{"username":"ich"}"#),
        (200, &list.to_string()),
        (201, "{}"),
        (200, "{}"),
    ]);
    with(ForgeKind::GitLab, &http, |f| {
        let list = f.load_talks("o/r", 3, 100).unwrap().items;
        let ids: Vec<_> = list.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a1", "c3", "d4"]);
        assert_eq!(list[0].spot, spot("src/suche.rs", 5, false));
        assert!(list[0].can_resolve && !list[0].resolved && list[0].comments[1].mine);
        assert_eq!(list[1].spot, spot("src/alt.rs", 9, true));
        assert!(list[1].resolved);
        assert!(list[2].spot.is_none() && !list[2].can_resolve && !list[2].resolved);
        f.reply_to_talk("o/r", 3, &list[0], "Erledigt.").unwrap();
        f.resolve_talk("o/r", 3, &list[0]).unwrap();
        assert!(f.resolve_talk("o/r", 3, &talk("a/../b")).is_err());
    });
    let mr = "https://gitlab.com/api/v4/projects/o%2Fr/merge_requests/3/discussions/a1";
    assert_eq!(target(&http, 2), (Method::Post, format!("{mr}/notes")));
    assert_eq!(target(&http, 3), (Method::Put, mr.to_string()));
    assert_eq!(body(&http, 3), json!({ "resolved": true }));
}

#[test]
fn bitbucket_cloud_gespraeche() {
    let user = |id: &str| json!({ "uuid": id, "nickname": id, "display_name": "Name" });
    let list = json!({ "values": [
        { "id": 1, "content": { "raw": "Test?" }, "user": user("kim"), "deleted": false,
          "inline": { "path": "src/suche.rs", "to": 5, "from": null, "outdated": true },
          "links": { "html": { "href": "https://bitbucket.org/c1" } } },
        { "id": 2, "content": { "raw": "Welcher?" }, "user": user("ich"), "parent": { "id": 1 } },
        { "id": 3, "content": { "raw": "Der hier" }, "user": user("kim"), "parent": { "id": 2 } },
        { "id": 4, "content": { "raw": "" }, "deleted": true, "user": user("kim") },
        { "id": 5, "content": { "raw": "Alt" }, "user": user("kim"), "resolution": { "type": "x" },
          "inline": { "path": "src/alt.rs", "from": 9, "to": null } },
    ]});
    let http = FakeHttp::with(vec![
        (200, r#"{"uuid":"ich"}"#),
        (200, &list.to_string()),
        (201, "{}"),
        (409, "{}"),
    ]);
    with(ForgeKind::Bitbucket, &http, |f| {
        let list = f.load_talks("o/r", 3, 100).unwrap().items;
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].comments.len(), 3);
        assert!(list[0].comments[1].mine && !list[0].comments[2].mine);
        assert_eq!(list[0].spot, spot("src/suche.rs", 5, false));
        assert!(list[0].outdated);
        assert_eq!(list[1].spot, spot("src/alt.rs", 9, true));
        assert!(list[1].resolved);
        f.reply_to_talk("o/r", 3, &list[0], "Erledigt.").unwrap();
        // 409: Jemand war schneller.
        f.resolve_talk("o/r", 3, &list[0]).unwrap();
    });
    assert_eq!(
        body(&http, 2),
        json!({ "content": { "raw": "Erledigt." }, "parent": { "id": 1 } })
    );
    assert!(
        http.request(3)
            .url
            .ends_with("/pullrequests/3/comments/1/resolve")
    );
}

#[test]
fn bitbucket_data_center_gespraeche() {
    let comment = |id: u64, who: &str, more: Value| {
        let mut raw = json!({ "id": id, "text": "Text", "author": { "name": who }, "createdDate": id * 1000, "comments": [] });
        raw.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        raw
    };
    let thread = comment(
        1,
        "kim",
        json!({ "comments": [comment(3, "kim", json!({})), comment(2, "Ich", json!({}))] }),
    );
    let anchor = json!({ "path": "src/suche.rs", "line": 5, "lineType": "ADDED", "fileType": "TO", "orphaned": false });
    let list = json!({ "isLastPage": true, "values": [
        { "id": 13, "action": "COMMENTED", "comment": comment(4, "kim", json!({ "threadResolved": true })) },
        { "id": 12, "action": "COMMENTED", "comment": thread, "commentAnchor": anchor },
        { "id": 11, "action": "COMMENTED", "comment": thread, "commentAnchor": anchor },
        { "id": 10, "action": "OPENED" },
    ]});
    let http = FakeHttp::with(vec![
        (200, &list.to_string()),
        (201, "{}"),
        (200, r#"{"version":7,"severity":"NORMAL"}"#),
        (200, "{}"),
        (200, r#"{"version":2,"severity":"BLOCKER"}"#),
        (200, "{}"),
    ]);
    with(ForgeKind::BitbucketServer, &http, |f| {
        let list = f.load_talks("o/r", 3, 100).unwrap().items;
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].spot, spot("src/suche.rs", 5, false));
        let mine: Vec<_> = list[0].comments.iter().map(|c| c.mine).collect();
        assert_eq!(mine, [false, true, false]);
        assert!(list[1].resolved && list[1].spot.is_none());
        f.reply_to_talk("o/r", 3, &list[0], "Erledigt.").unwrap();
        f.resolve_talk("o/r", 3, &list[0]).unwrap();
        f.resolve_talk("o/r", 3, &list[0]).unwrap();
        assert!(!f.can_rerun_ci());
        assert!(f.rerun_ci("o/r", HEAD).is_err());
    });
    assert_eq!(body(&http, 1)["parent"], json!({ "id": 1 }));
    assert_eq!(
        body(&http, 3),
        json!({ "version": 7, "threadResolved": true })
    );
    // Aufgaben kennen statt dessen einen Zustand.
    assert_eq!(body(&http, 5), json!({ "version": 2, "state": "RESOLVED" }));
}

#[test]
fn azure_gespraeche() {
    let comment = |id: u64, who: &str, kind: &str| json!({ "id": id, "content": "Text", "commentType": kind, "author": { "id": who, "displayName": who } });
    let list = json!({ "value": [
        { "id": 5, "status": "active", "threadContext": { "filePath": "/src/suche.rs", "rightFileStart": { "line": 5, "offset": 1 } },
          "comments": [comment(1, "kim", "text"), comment(2, "ich", "text")] },
        { "id": 6, "comments": [comment(1, "kim", "system")] },
        { "id": 7, "status": "byDesign", "threadContext": { "filePath": "/src/alt.rs", "leftFileStart": { "line": 9, "offset": 1 } },
          "comments": [comment(1, "kim", "text")] },
        { "id": 8, "isDeleted": true, "comments": [comment(1, "kim", "text")] },
    ]});
    let http = FakeHttp::with(vec![
        (200, r#"{"authenticatedUser":{"id":"ich"}}"#),
        (200, &list.to_string()),
        (200, "{}"),
        (200, "{}"),
    ]);
    with(ForgeKind::AzureDevOps, &http, |f| {
        let list = f.load_talks("p/r", 3, 100).unwrap().items;
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].spot, spot("src/suche.rs", 5, false));
        assert!(!list[0].resolved && list[0].comments[1].mine);
        assert_eq!(list[1].spot, spot("src/alt.rs", 9, true));
        assert!(list[1].resolved);
        f.reply_to_talk("p/r", 3, &list[0], "Erledigt.").unwrap();
        f.resolve_talk("p/r", 3, &list[0]).unwrap();
    });
    let threads = "https://dev.azure.com/werft/p/_apis/git/repositories/r/pullrequests/3/threads/5";
    assert_eq!(
        target(&http, 2),
        (Method::Post, format!("{threads}/comments?api-version=7.1"))
    );
    assert_eq!(
        target(&http, 3),
        (Method::Patch, format!("{threads}?api-version=7.1"))
    );
    assert_eq!(body(&http, 3), json!({ "status": "fixed" }));
}

// --- CI neu starten ---

#[test]
fn github_und_gitea_starten_nur_rote_laeufe_neu() {
    let runs = r#"{"workflow_runs":[
      {"id": 1, "status": "completed", "conclusion": "success"},
      {"id": 2, "status": "completed", "conclusion": "failure"},
      {"id": 3, "status": "in_progress", "conclusion": null}]}"#;
    let http = FakeHttp::with(vec![(200, runs), (201, "")]);
    let started = with(ForgeKind::GitHub, &http, |f| f.rerun_ci("o/r", HEAD));
    assert_eq!(started.unwrap(), 1);
    assert_eq!(
        target(&http, 1),
        (
            Method::Post,
            "https://api.github.com/repos/o/r/actions/runs/2/rerun-failed-jobs".into()
        )
    );
    // Forgejo kennt nur den ganzen Lauf.
    let http = FakeHttp::with(vec![(200, runs), (404, ""), (204, "")]);
    let started = with(ForgeKind::Gitea, &http, |f| f.rerun_ci("o/r", HEAD));
    assert_eq!(started.unwrap(), 1);
    assert!(http.request(2).url.ends_with("/actions/runs/2/rerun"));
}

#[test]
fn gitlab_wiederholt_gescheiterte_pipelines() {
    let http = FakeHttp::with(vec![(200, r#"[{"id":44}]"#), (201, "{}")]);
    let started = with(ForgeKind::GitLab, &http, |f| f.rerun_ci("o/r", HEAD));
    assert_eq!(started.unwrap(), 1);
    assert!(
        http.request(0)
            .url
            .contains(&format!("sha={HEAD}&status=failed"))
    );
    assert!(http.request(1).url.ends_with("/pipelines/44/retry"));
}

#[test]
fn bitbucket_startet_eine_neue_pipeline_fuer_dasselbe_ziel() {
    let statuses = r#"{"values":[
      {"name":"P","state":"FAILED","url":"https://bitbucket.org/o/r/addon/pipelines/home#!/results/9"},
      {"name":"Q","state":"SUCCESSFUL","url":"https://bitbucket.org/o/r/addon/pipelines/home#!/results/8"}]}"#;
    let pipelines = json!({ "values": [
        { "build_number": 9, "uuid": "{a}", "target": {
            "type": "pipeline_ref_target", "ref_type": "branch", "ref_name": "suche",
            "commit": { "type": "commit", "hash": HEAD, "links": {} }, "selector": { "type": "default" } } },
        { "build_number": 8, "target": { "type": "pipeline_ref_target" } },
    ]});
    let http = FakeHttp::with(vec![
        (200, statuses),
        (200, &pipelines.to_string()),
        (201, "{}"),
    ]);
    let started = with(ForgeKind::Bitbucket, &http, |f| f.rerun_ci("o/r", HEAD));
    assert_eq!(started.unwrap(), 1);
    assert_eq!(
        body(&http, 2)["target"],
        json!({ "type": "pipeline_ref_target", "ref_type": "branch", "ref_name": "suche",
            "selector": { "type": "default" }, "commit": { "type": "commit", "hash": HEAD } })
    );
}

#[test]
fn azure_wiederholt_gescheiterte_abschnitte() {
    let statuses = r#"{"value":[{"state":"failed","context":{"name":"Build"},
      "targetUrl":"https://dev.azure.com/werft/p/_build/results?buildId=42"}]}"#;
    let timeline = r#"{"records":[
      {"type":"Stage","identifier":"Tests","result":"failed"},
      {"type":"Stage","identifier":"Bauen","result":"succeeded"},
      {"type":"Job","identifier":"Tests.Job","result":"failed"}]}"#;
    let http = FakeHttp::with(vec![(200, statuses), (200, timeline), (204, "")]);
    let started = with(ForgeKind::AzureDevOps, &http, |f| f.rerun_ci("p/r", HEAD));
    assert_eq!(started.unwrap(), 1);
    assert_eq!(
        target(&http, 2),
        (
            Method::Patch,
            "https://dev.azure.com/werft/p/_apis/build/builds/42/stages/Tests?api-version=7.1"
                .into()
        )
    );
    assert_eq!(
        body(&http, 2),
        json!({ "state": "retry", "forceRetryAllJobs": false })
    );
}
