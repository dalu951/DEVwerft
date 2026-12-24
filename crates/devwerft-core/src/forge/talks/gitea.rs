//! Gitea und Forgejo. Die API kennt keine Fäden, nur Reviews mit Kommentaren:
//! Was zum selben Review, zur selben Datei und zur selben Zeile gehört, ist ein
//! Gespräch.

use serde_json::{Value, json};

use super::{Spot, Talk, TalkComment, id, line, link, text};
use crate::forge::error::ForgeError;
use crate::forge::github::GitHubLike;
use crate::forge::http::HttpClient;
use crate::forge::types::Listing;

pub(super) fn load<H: HttpClient>(
    forge: &GitHubLike<'_, H>,
    repo: &str,
    number: u64,
    limit: usize,
) -> Result<Listing<Talk>, ForgeError> {
    let me = forge
        .rest
        .get::<Value>("/user")
        .map(|user| text(&user, "/login"))
        .unwrap_or_default();
    let comment = |raw: &Value| {
        let author = text(raw, "/user/login");
        TalkComment {
            id: id(&raw["id"]),
            mine: !me.is_empty() && author == me,
            author,
            body: text(raw, "/body"),
            // Reviews nennen statt dessen, wann sie abgeschickt wurden.
            created_at: link(raw, "/created_at").unwrap_or_else(|| text(raw, "/submitted_at")),
        }
    };
    let note = |kind: &str, raw: &Value| {
        let comment = comment(raw);
        (!comment.body.trim().is_empty()).then(|| Talk {
            id: format!("{kind}:{}", comment.id),
            spot: None,
            resolved: false,
            can_resolve: false,
            outdated: false,
            url: link(raw, "/html_url"),
            comments: vec![comment],
        })
    };
    let key = |v: &Value| v["id"].to_string();
    let notes = forge.pages(
        &format!("/repos/{repo}/issues/{number}/comments?"),
        "",
        limit,
        key,
    )?;
    let mut items: Vec<Talk> = notes
        .items
        .iter()
        .filter_map(|raw| note("comments", raw))
        .collect();
    let reviews = forge.pages(
        &format!("/repos/{repo}/pulls/{number}/reviews?"),
        "",
        limit,
        key,
    )?;
    for review in &reviews.items {
        // Noch nicht abgeschickte Reviews sieht nur, wer sie schreibt.
        if review["state"] == "PENDING" {
            continue;
        }
        items.extend(note("reviews", review));
        if review["comments_count"].as_u64() == Some(0) {
            continue;
        }
        let review_id = id(&review["id"]);
        let raws: Vec<Value> = forge.rest.get(&format!(
            "/repos/{repo}/pulls/{number}/reviews/{review_id}/comments"
        ))?;
        let start = items.len();
        for raw in &raws {
            let new = line(&raw["position"]);
            let old = line(&raw["original_position"]);
            let spot = Spot {
                path: text(raw, "/path"),
                line: new.or(old),
                old: new.is_none() && old.is_some(),
            };
            let resolved = !raw["resolver"].is_null();
            if let Some(talk) = items[start..]
                .iter_mut()
                .find(|t| t.spot.as_ref() == Some(&spot))
            {
                talk.comments.push(comment(raw));
                talk.resolved |= resolved;
                continue;
            }
            items.push(Talk {
                id: format!("thread:{review_id}:{}", id(&raw["id"])),
                outdated: spot.line.is_none(),
                spot: Some(spot),
                resolved,
                can_resolve: true,
                url: link(raw, "/html_url"),
                comments: vec![comment(raw)],
            });
        }
    }
    Ok(Listing {
        items,
        truncated: notes.truncated || reviews.truncated,
    })
}

pub(super) fn resolve<H: HttpClient>(
    forge: &GitHubLike<'_, H>,
    repo: &str,
    comment: u64,
) -> Result<(), ForgeError> {
    forge
        .rest
        .tell(
            &format!("/repos/{repo}/pulls/comments/{comment}/resolve"),
            &json!({}),
        )
        .map_err(|err| match err {
            ForgeError::NotFound | ForgeError::Api { status: 405, .. } => {
                ForgeError::Unsupported("Diskussionen auflösen")
            }
            err => err,
        })
}
