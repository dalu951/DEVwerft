//! GitHub: Ob ein Gespräch erledigt ist, steht nur in der GraphQL-API.
//! Gitea teilt sich den Adapter, seine Gespräche stehen in `gitea.rs`.

use serde_json::{Value, json};

use super::{
    LineComment, RerunScope, Spot, Talk, TalkComment, Talks, gitea, line, link, number, quoted,
    text,
};
use crate::forge::ci::{CiState, checked_sha};
use crate::forge::client::{Forge, checked_repo};
use crate::forge::error::ForgeError;
use crate::forge::github::{Dialect, GitHubLike};
use crate::forge::http::HttpClient;
use crate::forge::paging::LIST_LIMIT;
use crate::forge::types::Listing;

const THREADS: &str = "query($owner:String!,$name:String!,$number:Int!,$after:String){\
repository(owner:$owner,name:$name){pullRequest(number:$number){\
reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor}nodes{\
id isResolved viewerCanResolve isOutdated path line originalLine diffSide \
comments(first:100){pageInfo{hasNextPage}nodes{...c}}}}}}}\
fragment c on PullRequestReviewComment{databaseId body createdAt url viewerDidAuthor author{__typename login}}";

const NOTES: &str = "query($owner:String!,$name:String!,$number:Int!){\
repository(owner:$owner,name:$name){pullRequest(number:$number){\
comments(last:100){pageInfo{hasPreviousPage}nodes{databaseId body createdAt url isMinimized viewerDidAuthor author{__typename login}}}\
reviews(last:100){pageInfo{hasPreviousPage}nodes{databaseId body createdAt:submittedAt url viewerDidAuthor author{__typename login}}}}}}";

const RESOLVE: &str = "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{id}}}";

impl<H: HttpClient> Talks for GitHubLike<'_, H> {
    fn post_review(
        &self,
        repo: &str,
        number: u64,
        head_sha: &str,
        overview: &str,
        comments: &[LineComment],
    ) -> Result<usize, ForgeError> {
        let path = checked_repo(repo)?;
        if comments.is_empty() {
            self.comment_on_pull_request(repo, number, overview)?;
            return Ok(0);
        }
        let items: Vec<Value> = comments
            .iter()
            .map(|c| match self.dialect {
                Dialect::GitHub => {
                    json!({ "path": c.path, "line": c.line, "side": "RIGHT", "body": c.body })
                }
                Dialect::Gitea => {
                    json!({ "path": c.path, "new_position": c.line, "old_position": 0, "body": c.body })
                }
            })
            .collect();
        let sent = self.rest.tell(
            &format!("/repos/{path}/pulls/{number}/reviews"),
            &json!({
                "commit_id": head_sha,
                "event": "COMMENT",
                "body": overview,
                "comments": items,
            }),
        );
        match sent {
            Ok(()) => Ok(comments.len()),
            // Abgelehnt heißt: Es steht noch nichts dort. Bei einem Netzfehler
            // wäre das nicht sicher, ein zweiter Versuch stünde doppelt da.
            Err(ForgeError::Api { status: 422, .. }) => {
                self.comment_on_pull_request(repo, number, overview)?;
                Ok(0)
            }
            Err(err) => Err(err),
        }
    }

    fn load_talks(
        &self,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Listing<Talk>, ForgeError> {
        let repo = checked_repo(repo)?;
        match self.dialect {
            Dialect::GitHub => self.github_talks(repo, number, limit),
            Dialect::Gitea => gitea::load(self, repo, number, limit),
        }
    }

    fn reply_to_talk(
        &self,
        repo: &str,
        pull: u64,
        talk: &Talk,
        body: &str,
    ) -> Result<(), ForgeError> {
        let Some((_, first)) = thread(&talk.id) else {
            return self.comment_on_pull_request(repo, pull, &quoted(talk, body));
        };
        let path = checked_repo(repo)?;
        let first = number(first)?;
        let sent = self.rest.tell(
            &format!("/repos/{path}/pulls/{pull}/comments/{first}/replies"),
            &json!({ "body": body }),
        );
        match (sent, self.dialect) {
            // Ältere Gitea-Versionen können Fäden über die API nicht fortsetzen.
            (Err(ForgeError::NotFound | ForgeError::Api { status: 405, .. }), Dialect::Gitea) => {
                self.comment_on_pull_request(repo, pull, &quoted(talk, body))
            }
            (sent, _) => sent,
        }
    }

    fn resolve_talk(&self, repo: &str, _number: u64, talk: &Talk) -> Result<(), ForgeError> {
        let Some((node, first)) = thread(&talk.id) else {
            return Err(ForgeError::Unsupported("Allgemeine Kommentare auflösen"));
        };
        match self.dialect {
            Dialect::GitHub => self.graphql(RESOLVE, &json!({ "id": node })).map(drop),
            Dialect::Gitea => gitea::resolve(self, checked_repo(repo)?, number(first)?),
        }
    }

    fn rerun_scope(&self) -> RerunScope {
        match self.dialect {
            Dialect::GitHub => RerunScope::Failed,
            // Forgejo startet nur den ganzen Lauf neu.
            Dialect::Gitea => RerunScope::Whole,
        }
    }

    fn rerun_ci(&self, repo: &str, sha: &str) -> Result<usize, ForgeError> {
        let repo = checked_repo(repo)?;
        let sha = checked_sha(sha)?;
        let runs = self.pages(
            &format!("/repos/{repo}/actions/runs?head_sha={sha}&"),
            "workflow_runs",
            LIST_LIMIT,
            |r: &Value| r["id"].to_string(),
        )?;
        let failed = runs.items.iter().filter_map(|run| {
            let word = run["conclusion"].as_str().or(run["status"].as_str())?;
            (CiState::from_word(word) == Some(CiState::Failure)).then(|| run["id"].as_u64())?
        });
        let mut started = 0;
        for run in failed {
            let path = format!("/repos/{repo}/actions/runs/{run}");
            let nothing = json!({});
            match (
                self.rest
                    .tell(&format!("{path}/rerun-failed-jobs"), &nothing),
                self.dialect,
            ) {
                // Forgejo startet nur den ganzen Lauf neu.
                (
                    Err(ForgeError::NotFound | ForgeError::Api { status: 405, .. }),
                    Dialect::Gitea,
                ) => self.rest.tell(&format!("{path}/rerun"), &nothing)?,
                (sent, _) => sent?,
            }
            started += 1;
        }
        Ok(started)
    }
}

/// `thread:<Knoten>:<erster Kommentar>`, sonst ist es ein allgemeiner Kommentar.
fn thread(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("thread:")?.rsplit_once(':')
}

impl<H: HttpClient> GitHubLike<'_, H> {
    pub(in crate::forge) fn graphql(
        &self,
        query: &str,
        variables: &Value,
    ) -> Result<Value, ForgeError> {
        let mut answer: Value = self.graph.post(
            "/graphql",
            &json!({ "query": query, "variables": variables }),
        )?;
        // Fehler kommen hier mit Status 200.
        if let Some(error) = answer["errors"].get(0) {
            return Err(match error["type"].as_str() {
                Some("NOT_FOUND") => ForgeError::NotFound,
                Some("RATE_LIMITED") => ForgeError::RateLimited { until: None },
                _ => ForgeError::Api {
                    status: 200,
                    message: text(error, "/message"),
                },
            });
        }
        Ok(answer["data"].take())
    }

    fn github_talks(
        &self,
        repo: &str,
        number: u64,
        limit: usize,
    ) -> Result<Listing<Talk>, ForgeError> {
        let (owner, name) = repo.split_once('/').unwrap_or_default();
        let mut variables = json!({ "owner": owner, "name": name, "number": number });
        let pull = "/repository/pullRequest";
        let mut data = self.graphql(NOTES, &variables)?;
        let notes = data
            .pointer_mut(pull)
            .filter(|p| !p.is_null())
            .ok_or(ForgeError::NotFound)?
            .take();
        let mut truncated = false;
        let mut items = Vec::new();
        for kind in ["comments", "reviews"] {
            let list = &notes[kind];
            truncated |= list["pageInfo"]["hasPreviousPage"] == true;
            items.extend(nodes(list).filter_map(|c| note(kind, c)));
        }
        loop {
            let data = self.graphql(THREADS, &variables)?;
            let page = data
                .pointer(&format!("{pull}/reviewThreads"))
                .ok_or(ForgeError::NotFound)?;
            for raw in nodes(page) {
                truncated |= raw["comments"]["pageInfo"]["hasNextPage"] == true;
                items.extend(review_thread(raw));
            }
            let more = page["pageInfo"]["hasNextPage"] == true;
            let next = page["pageInfo"]["endCursor"].as_str();
            match next {
                Some(next) if more && items.len() < limit => variables["after"] = json!(next),
                _ => {
                    truncated |= more;
                    break;
                }
            }
        }
        Ok(Listing { items, truncated })
    }
}

fn nodes(list: &Value) -> impl Iterator<Item = &Value> {
    list["nodes"].as_array().into_iter().flatten()
}

fn comment(raw: &Value) -> TalkComment {
    let mut author = text(raw, "/author/login");
    if raw["author"]["__typename"] == "Bot" && !author.ends_with("[bot]") {
        author.push_str("[bot]");
    }
    TalkComment {
        id: super::id(&raw["databaseId"]),
        author,
        mine: raw["viewerDidAuthor"] == true,
        body: text(raw, "/body"),
        created_at: text(raw, "/createdAt"),
    }
}

/// Allgemeiner Kommentar oder Text eines Reviews. Reviews haben oft keinen.
fn note(kind: &str, raw: &Value) -> Option<Talk> {
    let comment = comment(raw);
    if comment.body.trim().is_empty() || raw["isMinimized"] == true {
        return None;
    }
    Some(Talk {
        id: format!("{kind}:{}", comment.id),
        spot: None,
        resolved: false,
        can_resolve: false,
        outdated: false,
        url: link(raw, "/url"),
        comments: vec![comment],
    })
}

fn review_thread(raw: &Value) -> Option<Talk> {
    let comments: Vec<TalkComment> = nodes(&raw["comments"]).map(comment).collect();
    let first = comments.first()?.id.clone();
    let resolved = raw["isResolved"] == true;
    Some(Talk {
        id: format!("thread:{}:{first}", text(raw, "/id")),
        spot: Some(Spot {
            path: text(raw, "/path"),
            line: line(&raw["line"]).or_else(|| line(&raw["originalLine"])),
            old: raw["diffSide"] == "LEFT",
        }),
        resolved,
        can_resolve: resolved || raw["viewerCanResolve"] == true,
        outdated: raw["isOutdated"] == true,
        url: raw
            .pointer("/comments/nodes/0")
            .and_then(|c| link(c, "/url")),
        comments,
    })
}
