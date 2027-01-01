//! GitHub (inkl. Enterprise) und Gitea/Forgejo. Beide APIs sind für die
//! genutzten Endpunkte fast gleich, Unterschiede stecken in `Dialect`.

use std::hash::Hash;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::ci::{CiCheck, CiState, checked_sha, log_id};
use super::client::{Forge, checked_repo};
use super::error::ForgeError;
use super::http::HttpClient;
use super::paging::LIST_LIMIT;
use super::rest::Rest;
use super::types::{
    ForgeRepo, ForgeUser, Issue, Listing, MergeMethod, NewIssue, NewPullRequest, NewRelease,
    PrComment, PrState, PullRequest, PullRequestDetail, RepoComment, Since,
};

#[derive(Debug, Clone, Copy)]
pub(crate) enum Dialect {
    GitHub,
    Gitea,
}

impl Dialect {
    fn page_param(self) -> &'static str {
        match self {
            Dialect::GitHub => "per_page",
            Dialect::Gitea => "limit",
        }
    }

    /// Größte erlaubte Seite. Gitea kürzt in der Voreinstellung auf 50.
    fn page_size(self) -> usize {
        match self {
            Dialect::GitHub => 100,
            Dialect::Gitea => 50,
        }
    }
}

pub(crate) struct GitHubLike<'a, H: HttpClient> {
    pub(super) rest: Rest<'a, H>,
    /// GraphQL liegt neben der REST-API, bei GitHub Enterprise unter `/api`.
    pub(super) graph: Rest<'a, H>,
    pub(super) dialect: Dialect,
}

impl<'a, H: HttpClient> GitHubLike<'a, H> {
    pub(crate) fn new(api_base: String, token: &str, dialect: Dialect, http: &'a H) -> Self {
        let auth = match dialect {
            Dialect::GitHub => format!("Bearer {token}"),
            Dialect::Gitea => format!("token {token}"),
        };
        let graph = api_base
            .strip_suffix("/v3")
            .unwrap_or(&api_base)
            .to_string();
        Self {
            graph: Rest::new(graph, auth.clone(), http),
            rest: Rest::new(api_base, auth, http),
            dialect,
        }
    }
}

impl<H: HttpClient> Forge for GitHubLike<'_, H> {
    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: RawUser = self.rest.get("/user")?;
        Ok(ForgeUser {
            login: raw.login,
            name: raw.name.or(raw.full_name).filter(|n| !n.is_empty()),
        })
    }

    fn load_repos(&self, limit: usize) -> Result<Listing<ForgeRepo>, ForgeError> {
        let sort = match self.dialect {
            Dialect::GitHub => "sort=updated&",
            Dialect::Gitea => "",
        };
        self.pages(
            &format!("/user/repos?{sort}"),
            "",
            limit,
            |r: &ForgeRepo| r.full_name.clone(),
        )
    }

    fn create_repo(&self, name: &str) -> Result<ForgeRepo, ForgeError> {
        self.rest.post(
            "/user/repos",
            &json!({ "name": name, "private": true, "auto_init": false }),
        )
    }

    fn load_pull_requests(
        &self,
        repo: &str,
        state: PrState,
        limit: usize,
    ) -> Result<Listing<PullRequest>, ForgeError> {
        let repo = checked_repo(repo)?;
        let path = format!("/repos/{repo}/pulls?state={}&", state.as_str());
        let raw = self.pages(&path, "", limit, |p: &RawPull| p.number)?;
        Ok(raw.map(RawPull::into_pull))
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let repo = checked_repo(repo)?;
        let raw: RawPull = self.rest.post(&format!("/repos/{repo}/pulls"), pr)?;
        Ok(raw.into_pull())
    }

    fn load_open_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let repo = checked_repo(repo)?;
        // Der Issues-Endpunkt liefert bei beiden Diensten auch Pull Requests.
        let sort = match self.dialect {
            Dialect::GitHub => "sort=updated&direction=asc&",
            Dialect::Gitea => "",
        };
        let path = format!("/repos/{repo}/issues?state=open&{sort}");
        let raw = self.pages(&path, "", limit, |i: &RawIssue| i.number)?;
        Ok(raw.map(RawIssue::into_issue).oldest_first())
    }

    fn newest_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let repo = checked_repo(repo)?;
        // Gitea sortiert von sich aus so und kann Pull Requests weglassen.
        let query = match self.dialect {
            Dialect::GitHub => "sort=created&direction=desc&",
            Dialect::Gitea => "type=issues&",
        };
        let path = format!("/repos/{repo}/issues?state=open&{query}");
        let raw = self.pages(&path, "", limit, |i: &RawIssue| i.number)?;
        let mut list = raw.map(RawIssue::into_issue);
        list.items.retain(|i| !i.is_pull_request);
        Ok(list)
    }

    fn recent_comments(
        &self,
        repo: &str,
        since: Since,
        limit: usize,
    ) -> Result<Listing<RepoComment>, ForgeError> {
        let repo = checked_repo(repo)?;
        let sort = match self.dialect {
            Dialect::GitHub => "sort=created&direction=asc&",
            Dialect::Gitea => "",
        };
        let path = format!(
            "/repos/{repo}/issues/comments?since={}&{sort}",
            since.rfc3339()
        );
        let raw = self.pages(&path, "", limit, |c: &RawComment| c.id)?;
        Ok(raw.map(RawComment::into_comment))
    }

    fn add_labels(
        &self,
        repo: &str,
        number: u64,
        _is_pull_request: bool,
        labels: &[String],
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        let _: Value = self.rest.post(
            &format!("/repos/{repo}/issues/{number}/labels"),
            &json!({ "labels": labels }),
        )?;
        Ok(())
    }

    fn close_with_comment(
        &self,
        repo: &str,
        number: u64,
        is_pull_request: bool,
        comment: &str,
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        if !comment.trim().is_empty() {
            let _: Value = self.rest.post(
                &format!("/repos/{repo}/issues/{number}/comments"),
                &json!({ "body": comment }),
            )?;
        }
        // Gitea schließt Pull Requests nur über den Pulls-Endpunkt.
        let kind = match (self.dialect, is_pull_request) {
            (Dialect::Gitea, true) => "pulls",
            _ => "issues",
        };
        let _: Value = self.rest.patch(
            &format!("/repos/{repo}/{kind}/{number}"),
            &json!({ "state": "closed" }),
        )?;
        Ok(())
    }

    fn comment_on_pull_request(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        // Allgemeine Kommentare laufen bei beiden Diensten über den Issues-Endpunkt.
        let _: Value = self.rest.post(
            &format!("/repos/{repo}/issues/{number}/comments"),
            &json!({ "body": body }),
        )?;
        Ok(())
    }

    fn create_release(&self, repo: &str, release: &NewRelease) -> Result<String, ForgeError> {
        let repo = checked_repo(repo)?;
        let created: Value = self.rest.post(
            &format!("/repos/{repo}/releases"),
            &json!({ "tag_name": release.tag, "name": release.name, "body": release.body }),
        )?;
        Ok(created["html_url"].as_str().unwrap_or_default().to_string())
    }

    fn ci_checks(&self, repo: &str, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        let repo = checked_repo(repo)?;
        let sha = checked_sha(sha)?;
        // Klassische Statusmeldungen (beide Dienste, bei Gitea auch Actions).
        let statuses = self.pages(
            &format!("/repos/{repo}/commits/{sha}/status?"),
            "statuses",
            LIST_LIMIT,
            Value::to_string,
        )?;
        let mut checks: Vec<CiCheck> = statuses
            .items
            .iter()
            .filter_map(|s| {
                let word = s["state"].as_str().or(s["status"].as_str()).unwrap_or("");
                CiCheck::new(
                    s["context"].as_str().unwrap_or_default(),
                    word,
                    s["target_url"].as_str(),
                    None,
                )
            })
            .collect();
        match self.dialect {
            // GitHub Actions melden sich nur als Check-Runs. Bei Actions ist die
            // ID des Check-Runs zugleich die des Jobs, dessen Protokoll es gibt.
            Dialect::GitHub => {
                let runs = self.pages(
                    &format!("/repos/{repo}/commits/{sha}/check-runs?"),
                    "check_runs",
                    LIST_LIMIT,
                    Value::to_string,
                )?;
                checks.extend(runs.items.iter().filter_map(|r| {
                    let word = match r["status"].as_str() {
                        Some("completed") => r["conclusion"].as_str().unwrap_or("neutral"),
                        other => other.unwrap_or("pending"),
                    };
                    let log = (r.pointer("/app/slug").and_then(Value::as_str)
                        == Some("github-actions"))
                    .then(|| r["id"].as_u64())
                    .flatten()
                    .map(|id| format!("job:{id}"));
                    CiCheck::new(
                        r["name"].as_str().unwrap_or_default(),
                        word,
                        r["html_url"].as_str(),
                        log,
                    )
                }));
            }
            // Gitea Actions: Jobs zum Commit suchen, damit ihr Protokoll
            // geladen werden kann. Ältere Versionen ohne diese API bleiben
            // ohne Protokoll.
            Dialect::Gitea => {
                if checks.iter().any(|c| c.state == CiState::Failure) {
                    let jobs = self.gitea_failed_jobs(repo, sha).unwrap_or_default();
                    for check in checks.iter_mut().filter(|c| c.state == CiState::Failure) {
                        check.log = jobs
                            .iter()
                            .find(|(_, name)| gitea_job_matches(&check.name, name))
                            .map(|(id, _)| format!("job:{id}"));
                    }
                }
            }
        }
        Ok(checks)
    }

    fn ci_log(&self, repo: &str, log: &str) -> Result<String, ForgeError> {
        let repo = checked_repo(repo)?;
        let id = log_id(log, "job")?;
        self.rest
            .get_text(&format!("/repos/{repo}/actions/jobs/{id}/logs"))
    }

    fn get_pull_request_detail(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestDetail, ForgeError> {
        let repo = checked_repo(repo)?;
        let raw: RawPull = self.rest.get(&format!("/repos/{repo}/pulls/{number}"))?;
        let raw_comments = self.pages(
            &format!("/repos/{repo}/issues/{number}/comments?"),
            "",
            LIST_LIMIT,
            |c: &Value| c["id"].to_string(),
        )?;
        let comments_truncated = raw_comments.truncated;
        let comments = raw_comments
            .items
            .into_iter()
            .map(|c| PrComment {
                id: c["id"]
                    .as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| c["id"].as_str().map(String::from))
                    .unwrap_or_default(),
                author: c
                    .pointer("/user/login")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                body: c["body"].as_str().unwrap_or_default().to_string(),
                created_at: c["created_at"].as_str().unwrap_or_default().to_string(),
            })
            .collect();
        let body = raw.body.clone().unwrap_or_default();
        let mergeable = raw.mergeable;
        Ok(PullRequestDetail {
            pr: raw.into_pull(),
            body,
            mergeable,
            comments,
            comments_truncated,
        })
    }

    fn pull_text(&self, repo: &str, number: u64) -> Result<(String, String), ForgeError> {
        let repo = checked_repo(repo)?;
        let raw: RawPull = self.rest.get(&format!("/repos/{repo}/pulls/{number}"))?;
        let body = raw.body.clone().unwrap_or_default();
        Ok((raw.into_pull().title, body))
    }

    fn rewrite_pull(
        &self,
        repo: &str,
        number: u64,
        title: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        let _: Value = self.rest.patch(
            &format!("/repos/{repo}/pulls/{number}"),
            &json!({ "title": title, "body": body }),
        )?;
        Ok(())
    }

    fn merge_pull_request(
        &self,
        repo: &str,
        number: u64,
        method: MergeMethod,
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        let name = match method {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let path = format!("/repos/{repo}/pulls/{number}/merge");
        match self.dialect {
            Dialect::GitHub => {
                let _: Value = self.rest.put(&path, &json!({ "merge_method": name }))?;
            }
            Dialect::Gitea => {
                let _: Value = self.rest.post(&path, &json!({ "Do": name }))?;
            }
        }
        Ok(())
    }

    fn create_issue(&self, repo: &str, issue: &NewIssue) -> Result<Issue, ForgeError> {
        let repo = checked_repo(repo)?;
        let mut payload = json!({
            "title": issue.title,
            "body": issue.body,
        });
        if !issue.labels.is_empty() && matches!(self.dialect, Dialect::GitHub) {
            payload["labels"] = json!(issue.labels);
        }
        let raw: RawIssue = self.rest.post(&format!("/repos/{repo}/issues"), &payload)?;
        Ok(raw.into_issue())
    }
}

impl<H: HttpClient> GitHubLike<'_, H> {
    /// Alle Seiten einer Liste. `path` endet auf `?` oder `&`.
    pub(super) fn pages<T: DeserializeOwned, K: Hash + Eq>(
        &self,
        path: &str,
        field: &str,
        limit: usize,
        key: impl Fn(&T) -> K,
    ) -> Result<Listing<T>, ForgeError> {
        let size = self.dialect.page_size();
        let path = format!("{path}{}={size}", self.dialect.page_param());
        self.rest.numbered(&path, size, field, limit, key)
    }

    /// Fehlgeschlagene Actions-Jobs (ID, Name) aller Läufe zu einem Commit.
    fn gitea_failed_jobs(&self, repo: &str, sha: &str) -> Result<Vec<(u64, String)>, ForgeError> {
        let runs: Value = self.rest.get(&format!(
            "/repos/{repo}/actions/runs?head_sha={sha}&limit=20"
        ))?;
        let mut jobs = Vec::new();
        for run in runs["workflow_runs"].as_array().into_iter().flatten() {
            let Some(run) = run["id"].as_u64() else {
                continue;
            };
            let list = self.pages(
                &format!("/repos/{repo}/actions/runs/{run}/jobs?"),
                "jobs",
                LIST_LIMIT,
                Value::to_string,
            )?;
            jobs.extend(
                list.items
                    .iter()
                    .filter(|j| {
                        let word = j["conclusion"].as_str().or(j["status"].as_str());
                        word.and_then(CiState::from_word) == Some(CiState::Failure)
                    })
                    .filter_map(|j| Some((j["id"].as_u64()?, j["name"].as_str()?.to_string()))),
            );
        }
        Ok(jobs)
    }
}

/// Gitea benennt den Status eines Jobs „Workflow / Job (Ereignis)“.
fn gitea_job_matches(context: &str, job: &str) -> bool {
    let job = job.trim();
    !job.is_empty()
        && (context == job
            || context.contains(&format!("/ {job} ("))
            || context.ends_with(&format!("/ {job}")))
}

#[derive(Deserialize)]
struct RawLabel {
    name: String,
}

#[derive(Deserialize)]
struct RawIssue {
    number: u64,
    title: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    labels: Vec<RawLabel>,
    user: RawLogin,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    comments: u64,
    #[serde(default)]
    pull_request: Option<Value>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    html_url: String,
}

impl RawIssue {
    fn into_issue(self) -> Issue {
        Issue {
            number: self.number,
            is_pull_request: self.pull_request.is_some_and(|p| !p.is_null()),
            draft: self.draft || self.title.starts_with("WIP:") || self.title.starts_with("[WIP]"),
            title: self.title,
            body: self.body.unwrap_or_default(),
            labels: self.labels.into_iter().map(|l| l.name).collect(),
            author: self.user.login,
            updated_at: self.updated_at,
            comments: self.comments,
            html_url: self.html_url,
        }
    }
}

#[derive(Deserialize)]
struct RawComment {
    id: u64,
    #[serde(default)]
    body: Option<String>,
    /// Fehlt bei gelöschten Konten.
    #[serde(default)]
    user: Option<RawLogin>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    issue_url: Option<String>,
    /// Gitea nennt bei Pull Requests diese Adresse statt `issue_url`.
    #[serde(default)]
    pull_request_url: Option<String>,
}

impl RawComment {
    fn into_comment(self) -> RepoComment {
        let number = [self.issue_url, self.pull_request_url]
            .into_iter()
            .flatten()
            .find_map(|url| url.rsplit('/').next()?.parse::<u64>().ok());
        RepoComment {
            id: self.id,
            on: number.map(|n| format!("#{n}")).unwrap_or_default(),
            author: self.user.map(|u| u.login).unwrap_or_default(),
            body: self.body.unwrap_or_default(),
            created_at: self.created_at,
            html_url: self.html_url,
        }
    }
}

#[derive(Deserialize)]
struct RawUser {
    login: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    full_name: Option<String>,
}

#[derive(Deserialize)]
struct RawRef {
    #[serde(rename = "ref")]
    name: String,
    #[serde(default)]
    sha: Option<String>,
}

#[derive(Deserialize)]
struct RawLogin {
    login: String,
}

#[derive(Deserialize)]
struct RawPull {
    number: u64,
    title: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    mergeable: Option<bool>,
    state: String,
    #[serde(default)]
    merged_at: Option<String>,
    #[serde(default)]
    draft: bool,
    user: RawLogin,
    head: RawRef,
    base: RawRef,
    #[serde(default)]
    html_url: String,
}

impl RawPull {
    fn into_pull(self) -> PullRequest {
        PullRequest {
            number: self.number,
            title: self.title,
            // Beide Dienste nennen auch Zusammengeführtes „closed“.
            state: if self.merged_at.is_some() {
                "merged".into()
            } else {
                self.state
            },
            draft: self.draft,
            author: self.user.login,
            head: self.head.name,
            sha: self.head.sha,
            base: self.base.name,
            html_url: self.html_url,
        }
    }
}
