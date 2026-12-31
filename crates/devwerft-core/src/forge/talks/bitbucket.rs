//! Bitbucket Cloud: eine flache Liste von Kommentaren, Antworten nennen ihren
//! Vorgänger.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use super::{
    LineComment, RerunScope, Spot, Talk, TalkComment, Talks, id, line, link, number, one_by_one,
    same_commit, text,
};
use crate::forge::bitbucket::{Bitbucket, Page};
use crate::forge::ci::{CiState, log_id};
use crate::forge::client::{Forge, checked_repo};
use crate::forge::error::ForgeError;
use crate::forge::http::HttpClient;
use crate::forge::types::Listing;

fn pull(repo: &str, number: u64) -> Result<String, ForgeError> {
    let repo = checked_repo(repo)?;
    Ok(format!("/repositories/{repo}/pullrequests/{number}"))
}

impl<H: HttpClient> Talks for Bitbucket<'_, H> {
    fn post_review(
        &self,
        repo: &str,
        number: u64,
        head_sha: &str,
        overview: &str,
        comments: &[LineComment],
    ) -> Result<usize, ForgeError> {
        self.comment_on_pull_request(repo, number, overview)?;
        if comments.is_empty() {
            return Ok(0);
        }
        let path = pull(repo, number)?;
        // Kommentare nennen hier keinen Commit, sie gelten immer dem neuesten.
        match self.rest.get::<Value>(&path) {
            Ok(raw) if same_commit(&text(&raw, "/source/commit/hash"), head_sha) => {}
            _ => return Ok(0),
        }
        Ok(one_by_one(comments, |c| {
            self.rest.tell(
                &format!("{path}/comments"),
                &json!({
                    "content": { "raw": c.body },
                    "inline": { "path": c.path, "to": c.line },
                }),
            )
        }))
    }

    fn load_talks(
        &self,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Listing<Talk>, ForgeError> {
        let path = pull(repo, number)?;
        let me = self
            .rest
            .get::<Value>("/user")
            .map(|user| text(&user, "/uuid"))
            .unwrap_or_default();
        let list = self.rest.linked(
            &format!("{path}/comments?pagelen=100"),
            limit,
            |c: &Value| c["id"].to_string(),
        )?;
        let parents: HashMap<u64, u64> = list
            .items
            .iter()
            .filter_map(|c| Some((c["id"].as_u64()?, c.pointer("/parent/id")?.as_u64()?)))
            .collect();
        let mut items: Vec<Talk> = Vec::new();
        for raw in &list.items {
            let Some(own) = raw["id"].as_u64() else {
                continue;
            };
            let mut root = own;
            // Die Grenze hält auch Antworten an, die im Kreis zeigen.
            for _ in 0..parents.len() {
                match parents.get(&root) {
                    Some(parent) => root = *parent,
                    None => break,
                }
            }
            let root = root.to_string();
            let at = match items.iter().position(|t| t.id == root) {
                Some(at) => at,
                None => {
                    items.push(Talk {
                        id: root,
                        spot: None,
                        resolved: false,
                        can_resolve: true,
                        outdated: false,
                        url: None,
                        comments: Vec::new(),
                    });
                    items.len() - 1
                }
            };
            let talk = &mut items[at];
            if own.to_string() == talk.id {
                talk.spot = spot(&raw["inline"]);
                talk.outdated = raw.pointer("/inline/outdated") == Some(&Value::Bool(true));
                talk.resolved = !raw["resolution"].is_null();
                talk.url = link(raw, "/links/html/href");
            }
            if raw["deleted"] == true || raw["pending"] == true {
                continue;
            }
            talk.comments.push(TalkComment {
                id: id(&raw["id"]),
                author: link(raw, "/user/nickname")
                    .unwrap_or_else(|| text(raw, "/user/display_name")),
                mine: !me.is_empty() && text(raw, "/user/uuid") == me,
                body: text(raw, "/content/raw"),
                created_at: text(raw, "/created_on"),
            });
        }
        items.retain(|t| !t.comments.is_empty());
        Ok(Listing {
            items,
            truncated: list.truncated,
        })
    }

    fn reply_to_talk(
        &self,
        repo: &str,
        pull_request: u64,
        talk: &Talk,
        body: &str,
    ) -> Result<(), ForgeError> {
        let path = pull(repo, pull_request)?;
        self.rest.tell(
            &format!("{path}/comments"),
            &json!({ "content": { "raw": body }, "parent": { "id": number(&talk.id)? } }),
        )
    }

    fn resolve_talk(&self, repo: &str, pull_request: u64, talk: &Talk) -> Result<(), ForgeError> {
        let path = pull(repo, pull_request)?;
        let sent = self.rest.tell(
            &format!("{path}/comments/{}/resolve", number(&talk.id)?),
            &json!({}),
        );
        match sent {
            // Schon erledigt.
            Err(ForgeError::Api { status: 409, .. }) => Ok(()),
            sent => sent,
        }
    }

    fn rerun_scope(&self) -> RerunScope {
        RerunScope::Unseen
    }

    /// Einzelne Schritte lassen sich über die API nicht wiederholen. Es startet
    /// eine neue Pipeline für dasselbe Ziel.
    fn rerun_ci(&self, repo: &str, sha: &str) -> Result<usize, ForgeError> {
        let failed: Vec<u64> = self
            .ci_checks(repo, sha)?
            .iter()
            .filter(|c| c.state == CiState::Failure)
            .filter_map(|c| log_id(c.log.as_deref()?, "pipeline").ok())
            .collect();
        if failed.is_empty() {
            return Ok(0);
        }
        let repo = checked_repo(repo)?;
        let recent: Page<Value> = self.rest.get(&format!(
            "/repositories/{repo}/pipelines?sort=-created_on&pagelen=100"
        ))?;
        let mut targets: Vec<Value> = Vec::new();
        for pipeline in &recent.values {
            let wanted = pipeline["build_number"]
                .as_u64()
                .is_some_and(|n| failed.contains(&n));
            let target = target(&pipeline["target"]);
            if wanted && !targets.contains(&target) {
                targets.push(target);
            }
        }
        for target in &targets {
            self.rest.tell(
                &format!("/repositories/{repo}/pipelines"),
                &json!({ "target": target }),
            )?;
        }
        Ok(targets.len())
    }
}

fn spot(inline: &Value) -> Option<Spot> {
    let new = line(&inline["to"]);
    let old = line(&inline["from"]);
    inline["path"].is_string().then(|| Spot {
        path: text(inline, "/path"),
        line: new.or(old),
        old: new.is_none() && old.is_some(),
    })
}

/// Das Ziel ohne die Angaben, die Bitbucket nur in Antworten dazuschreibt.
fn target(raw: &Value) -> Value {
    const KEEP: &[&str] = &[
        "type",
        "ref_type",
        "ref_name",
        "source",
        "destination",
        "selector",
    ];
    let mut out: Map<String, Value> = KEEP
        .iter()
        .filter(|key| !raw[**key].is_null())
        .map(|key| (key.to_string(), raw[*key].clone()))
        .collect();
    for key in ["commit", "destination_commit"] {
        if let Some(hash) = raw[key]["hash"].as_str() {
            out.insert(key.into(), json!({ "type": "commit", "hash": hash }));
        }
    }
    if let Some(id) = raw["pullrequest"]["id"].as_u64() {
        out.insert("pullrequest".into(), json!({ "id": id }));
    }
    Value::Object(out)
}
