//! GitLab: „Discussions“ an Merge Requests.

use serde_json::{Value, json};

use super::{LineComment, Spot, Talk, TalkComment, Talks, id, line, one_by_one, plain, text};
use crate::forge::ci::checked_sha;
use crate::forge::client::Forge;
use crate::forge::error::ForgeError;
use crate::forge::gitlab::{GitLab, project_id};
use crate::forge::http::HttpClient;
use crate::forge::paging::LIST_LIMIT;
use crate::forge::types::Listing;

fn merge_request(repo: &str, number: u64) -> Result<String, ForgeError> {
    Ok(format!(
        "/projects/{}/merge_requests/{number}",
        project_id(repo)?
    ))
}

impl<H: HttpClient> Talks for GitLab<'_, H> {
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
        let path = merge_request(repo, number)?;
        // Die Übersicht steht schon da. Ohne die Kennungen bleibt es dabei.
        let refs = match self.rest.get::<Value>(&path) {
            Ok(mut raw) if raw["diff_refs"]["head_sha"] == head_sha => raw["diff_refs"].take(),
            _ => return Ok(0),
        };
        Ok(one_by_one(comments, |c| {
            let mut position = json!({
                "position_type": "text",
                "base_sha": refs["base_sha"],
                "start_sha": refs["start_sha"],
                "head_sha": refs["head_sha"],
                "old_path": c.old_path,
                "new_path": c.path,
                "new_line": c.line,
            });
            // Unveränderte Zeilen findet GitLab nur mit beiden Nummern.
            if let Some(old) = c.old_line {
                position["old_line"] = json!(old);
            }
            self.rest.tell(
                &format!("{path}/discussions"),
                &json!({ "body": c.body, "position": position }),
            )
        }))
    }

    fn load_talks(
        &self,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Listing<Talk>, ForgeError> {
        let path = merge_request(repo, number)?;
        let me = self.current_user().map(|u| u.login).unwrap_or_default();
        let raw = self.pages(&format!("{path}/discussions?"), limit, |d: &Value| {
            d["id"].to_string()
        })?;
        Ok(Listing {
            items: raw.items.iter().filter_map(|d| talk(d, &me)).collect(),
            truncated: raw.truncated,
        })
    }

    fn reply_to_talk(
        &self,
        repo: &str,
        number: u64,
        talk: &Talk,
        body: &str,
    ) -> Result<(), ForgeError> {
        let path = merge_request(repo, number)?;
        self.rest.tell(
            &format!("{path}/discussions/{}/notes", plain(&talk.id)?),
            &json!({ "body": body }),
        )
    }

    fn resolve_talk(&self, repo: &str, number: u64, talk: &Talk) -> Result<(), ForgeError> {
        let path = merge_request(repo, number)?;
        let _: Value = self.rest.put(
            &format!("{path}/discussions/{}", plain(&talk.id)?),
            &json!({ "resolved": true }),
        )?;
        Ok(())
    }

    fn rerun_ci(&self, repo: &str, sha: &str) -> Result<usize, ForgeError> {
        let project = project_id(repo)?;
        let sha = checked_sha(sha)?;
        let failed = self.pages(
            &format!("/projects/{project}/pipelines?sha={sha}&status=failed&"),
            LIST_LIMIT,
            |p: &Value| p["id"].to_string(),
        )?;
        let mut started = 0;
        for pipeline in failed.items.iter().filter_map(|p| p["id"].as_u64()) {
            self.rest.tell(
                &format!("/projects/{project}/pipelines/{pipeline}/retry"),
                &json!({}),
            )?;
            started += 1;
        }
        Ok(started)
    }
}

fn talk(raw: &Value, me: &str) -> Option<Talk> {
    let notes: Vec<&Value> = raw["notes"]
        .as_array()
        .into_iter()
        .flatten()
        // Von GitLab selbst geschrieben, z. B. „added 1 commit“.
        .filter(|n| n["system"] != true)
        .collect();
    let first = notes.first()?;
    let position = &first["position"];
    let spot = position["position_type"].is_string().then(|| {
        let new = line(&position["new_line"]);
        let old = line(&position["old_line"]);
        let gone = new.is_none() && old.is_some();
        Spot {
            path: text(position, if gone { "/old_path" } else { "/new_path" }),
            line: new.or(old),
            old: gone,
        }
    });
    let resolvable = || notes.iter().filter(|n| n["resolvable"] == true);
    Some(Talk {
        id: text(raw, "/id"),
        spot,
        resolved: resolvable().next().is_some() && resolvable().all(|n| n["resolved"] == true),
        can_resolve: resolvable().next().is_some(),
        outdated: false,
        url: None,
        comments: notes
            .iter()
            .map(|n| {
                let author = text(n, "/author/username");
                TalkComment {
                    id: id(&n["id"]),
                    mine: !me.is_empty() && author == me,
                    author,
                    body: text(n, "/body"),
                    created_at: text(n, "/created_at"),
                }
            })
            .collect(),
    })
}
