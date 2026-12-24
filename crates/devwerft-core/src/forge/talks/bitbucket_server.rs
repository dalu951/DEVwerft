//! Bitbucket Data Center: Kommentare mit verschachtelten Antworten, zu finden
//! im Verlauf des Pull Requests.

use serde_json::{Value, json};

use super::{LineComment, Spot, Talk, TalkComment, Talks, id, line, number, one_by_one, text};
use crate::forge::bitbucket_server::{BitbucketServer, PAGE_SIZE, rfc3339_from_millis};
use crate::forge::client::Forge;
use crate::forge::error::ForgeError;
use crate::forge::http::HttpClient;
use crate::forge::types::Listing;

impl<H: HttpClient> BitbucketServer<'_, H> {
    fn pull(&self, repo: &str, number: u64) -> Result<String, ForgeError> {
        Ok(format!("{}/{number}", self.pulls_path(repo)?.0))
    }
}

impl<H: HttpClient> Talks for BitbucketServer<'_, H> {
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
        let path = self.pull(repo, number)?;
        // Kommentare gelten hier immer dem neuesten Stand.
        match self.rest.get::<Value>(&path) {
            Ok(raw) if text(&raw, "/fromRef/latestCommit") == head_sha => {}
            _ => return Ok(0),
        }
        Ok(one_by_one(comments, |c| {
            let mut anchor = json!({
                "path": c.path,
                "line": c.line,
                "lineType": if c.old_line.is_some() { "CONTEXT" } else { "ADDED" },
                "fileType": "TO",
                "diffType": "EFFECTIVE",
            });
            if c.old_path != c.path {
                anchor["srcPath"] = json!(c.old_path);
            }
            self.rest.tell(
                &format!("{path}/comments"),
                &json!({ "text": c.body, "anchor": anchor }),
            )
        }))
    }

    fn load_talks(
        &self,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Listing<Talk>, ForgeError> {
        let path = self.pull(repo, number)?;
        let list = self.rest.started(
            &format!("{path}/activities?limit={PAGE_SIZE}"),
            limit,
            |a: &Value| a["id"].to_string(),
        )?;
        let mut items: Vec<Talk> = Vec::new();
        // Der Verlauf nennt das Neueste zuerst und denselben Kommentar mehrmals.
        for activity in list.items.iter().rev() {
            let raw = &activity["comment"];
            let known = id(&raw["id"]);
            if activity["action"] != "COMMENTED"
                || known.is_empty()
                || items.iter().any(|t| t.id == known)
            {
                continue;
            }
            let anchor = &activity["commentAnchor"];
            let mut comments = Vec::new();
            self.collect(raw, &mut comments);
            comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
            items.push(Talk {
                id: known,
                spot: anchor["path"].is_string().then(|| Spot {
                    path: text(anchor, "/path"),
                    line: line(&anchor["line"]),
                    old: anchor["fileType"] == "FROM",
                }),
                resolved: raw["threadResolved"] == true || raw["state"] == "RESOLVED",
                can_resolve: true,
                outdated: anchor["orphaned"] == true,
                url: None,
                comments,
            });
        }
        Ok(Listing {
            items,
            truncated: list.truncated,
        })
    }

    fn reply_to_talk(
        &self,
        repo: &str,
        pull: u64,
        talk: &Talk,
        body: &str,
    ) -> Result<(), ForgeError> {
        self.rest.tell(
            &format!("{}/comments", self.pull(repo, pull)?),
            &json!({ "text": body, "parent": { "id": number(&talk.id)? } }),
        )
    }

    fn resolve_talk(&self, repo: &str, pull: u64, talk: &Talk) -> Result<(), ForgeError> {
        let path = format!("{}/comments/{}", self.pull(repo, pull)?, number(&talk.id)?);
        // Ändern braucht die aktuelle Version des Kommentars.
        let current: Value = self.rest.get(&path)?;
        let mut change = json!({ "version": current["version"] });
        if current["severity"] == "BLOCKER" {
            change["state"] = json!("RESOLVED");
        } else {
            change["threadResolved"] = json!(true);
        }
        let _: Value = self.rest.put(&path, &change)?;
        Ok(())
    }

    /// Die CI läuft hier immer auf einem fremden Server.
    fn can_rerun_ci(&self) -> bool {
        false
    }
}

impl<H: HttpClient> BitbucketServer<'_, H> {
    fn collect(&self, raw: &Value, comments: &mut Vec<TalkComment>) {
        let name = text(raw, "/author/name");
        comments.push(TalkComment {
            id: id(&raw["id"]),
            mine: [&name, &text(raw, "/author/slug")]
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&self.username)),
            author: if name.is_empty() {
                text(raw, "/author/displayName")
            } else {
                name
            },
            body: text(raw, "/text"),
            created_at: rfc3339_from_millis(raw["createdDate"].as_i64().unwrap_or_default()),
        });
        for answer in raw["comments"].as_array().into_iter().flatten() {
            self.collect(answer, comments);
        }
    }
}
