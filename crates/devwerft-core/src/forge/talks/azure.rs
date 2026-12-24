//! Azure DevOps: Threads an Pull Requests.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{
    LineComment, Spot, Talk, TalkComment, Talks, id, line, link, number, one_by_one, text,
};
use crate::forge::azure::{API_VERSION, AzureDevOps, ValueList, project_and_repo};
use crate::forge::ci::{CiState, log_id};
use crate::forge::client::{Forge, encode_segment};
use crate::forge::error::ForgeError;
use crate::forge::http::HttpClient;
use crate::forge::types::Listing;

/// So viele geänderte Dateien nennt Azure höchstens in einer Antwort.
const CHANGES: usize = 2000;

/// Neueste Iteration und die Kennung jeder geänderten Datei darin.
type Latest = (u64, HashMap<String, u64>);

impl<H: HttpClient> AzureDevOps<'_, H> {
    fn pull(&self, repo: &str, number: u64) -> Result<String, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        Ok(self.pull_path(&project, &repo, number))
    }

    /// Die neueste Iteration (jeder Push ist eine), wenn sie `head_sha` zeigt,
    /// und die Kennung, unter der sie jede Datei führt.
    fn iteration(&self, path: &str, head_sha: &str) -> Result<Option<Latest>, ForgeError> {
        let list: ValueList<Value> = self.rest.get(&format!("{path}/iterations?{API_VERSION}"))?;
        let newest = list.value.iter().max_by_key(|i| i["id"].as_u64());
        let Some(iteration) = newest
            .filter(|i| i["sourceRefCommit"]["commitId"] == head_sha)
            .and_then(|i| i["id"].as_u64())
        else {
            return Ok(None);
        };
        let mut files = HashMap::new();
        let mut skip = 0;
        loop {
            let page: Value = self.rest.get(&format!(
                "{path}/iterations/{iteration}/changes?$top={CHANGES}&$skip={skip}&{API_VERSION}"
            ))?;
            for entry in page["changeEntries"].as_array().into_iter().flatten() {
                if let Some(id) = entry["changeTrackingId"].as_u64() {
                    files.insert(text(entry, "/item/path"), id);
                }
            }
            match page["nextSkip"].as_u64() {
                Some(next) if next > skip => skip = next,
                _ => break,
            }
        }
        Ok(Some((iteration, files)))
    }
}

impl<H: HttpClient> Talks for AzureDevOps<'_, H> {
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
        let Ok(Some((iteration, files))) = self.iteration(&path, head_sha) else {
            return Ok(0);
        };
        let known = comments
            .iter()
            .filter(|c| files.contains_key(&format!("/{}", c.path)));
        Ok(one_by_one(known, |c| {
            let file = format!("/{}", c.path);
            let at = json!({ "line": c.line, "offset": 1 });
            self.rest.tell(
                &format!("{path}/threads?{API_VERSION}"),
                &json!({
                    "comments": [{ "parentCommentId": 0, "content": c.body, "commentType": 1 }],
                    "status": 1,
                    "threadContext": {
                        "filePath": file,
                        "rightFileStart": at,
                        "rightFileEnd": at,
                    },
                    "pullRequestThreadContext": {
                        "changeTrackingId": files[&file],
                        "iterationContext": {
                            "firstComparingIteration": 1,
                            "secondComparingIteration": iteration,
                        },
                    },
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
        let path = self.pull(repo, number)?;
        let me = self
            .rest
            .get::<Value>("/_apis/connectionData")
            .map(|data| text(&data, "/authenticatedUser/id"))
            .unwrap_or_default();
        // Azure liefert alle auf einmal.
        let list: ValueList<Value> = self.rest.get(&format!("{path}/threads?{API_VERSION}"))?;
        let mut items: Vec<Talk> = list.value.iter().filter_map(|t| talk(t, &me)).collect();
        let truncated = items.len() > limit;
        items.truncate(limit);
        Ok(Listing { items, truncated })
    }

    fn reply_to_talk(
        &self,
        repo: &str,
        pull: u64,
        talk: &Talk,
        body: &str,
    ) -> Result<(), ForgeError> {
        self.rest.tell(
            &format!(
                "{}/threads/{}/comments?{API_VERSION}",
                self.pull(repo, pull)?,
                number(&talk.id)?
            ),
            &json!({ "content": body, "parentCommentId": 1, "commentType": 1 }),
        )
    }

    fn resolve_talk(&self, repo: &str, pull: u64, talk: &Talk) -> Result<(), ForgeError> {
        let _: Value = self.rest.patch(
            &format!(
                "{}/threads/{}?{API_VERSION}",
                self.pull(repo, pull)?,
                number(&talk.id)?
            ),
            &json!({ "status": "fixed" }),
        )?;
        Ok(())
    }

    fn rerun_ci(&self, repo: &str, sha: &str) -> Result<usize, ForgeError> {
        let mut builds: Vec<u64> = self
            .ci_checks(repo, sha)?
            .iter()
            .filter(|c| c.state == CiState::Failure)
            .filter_map(|c| log_id(c.log.as_deref()?, "build").ok())
            .collect();
        builds.sort_unstable();
        builds.dedup();
        let (project, _) = project_and_repo(repo)?;
        let mut started = 0;
        for build in builds {
            let path = format!("/{project}/_apis/build/builds/{build}");
            let timeline: Value = self.rest.get(&format!("{path}/timeline?{API_VERSION}"))?;
            let stages = timeline["records"].as_array().into_iter().flatten();
            let failed = stages.filter(|r| {
                r["type"] == "Stage"
                    && r["result"].as_str().and_then(CiState::from_word) == Some(CiState::Failure)
            });
            let mut any = false;
            for stage in failed.filter_map(|r| r["identifier"].as_str()) {
                let _: Value = self.rest.patch(
                    &format!("{path}/stages/{}?{API_VERSION}", encode_segment(stage)),
                    &json!({ "state": "retry", "forceRetryAllJobs": false }),
                )?;
                any = true;
            }
            started += usize::from(any);
        }
        Ok(started)
    }
}

fn talk(raw: &Value, me: &str) -> Option<Talk> {
    if raw["isDeleted"] == true {
        return None;
    }
    let comments: Vec<TalkComment> = raw["comments"]
        .as_array()
        .into_iter()
        .flatten()
        // Von Azure selbst geschrieben, z. B. „hat zugestimmt“.
        .filter(|c| c["commentType"] != "system" && c["commentType"] != 3)
        .filter(|c| c["isDeleted"] != true)
        .map(|c| TalkComment {
            id: id(&c["id"]),
            author: text(c, "/author/displayName"),
            mine: !me.is_empty() && text(c, "/author/id") == me,
            body: text(c, "/content"),
            created_at: text(c, "/publishedDate"),
        })
        .collect();
    if comments.is_empty() {
        return None;
    }
    let context = &raw["threadContext"];
    let new = line(&context["rightFileStart"]["line"]);
    let old = line(&context["leftFileStart"]["line"]);
    Some(Talk {
        id: id(&raw["id"]),
        spot: link(context, "/filePath").map(|path| Spot {
            path: path.trim_start_matches('/').to_string(),
            line: new.or(old),
            old: new.is_none() && old.is_some(),
        }),
        resolved: matches!(
            raw["status"].as_str(),
            Some("fixed" | "wontFix" | "closed" | "byDesign")
        ),
        can_resolve: true,
        outdated: false,
        comments,
        url: None,
    })
}
