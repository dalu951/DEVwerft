//! GitLab (gitlab.com und selbst gehostet), REST-API v4. Merge Requests werden
//! auf die gemeinsamen Pull-Request-Typen abgebildet.

use std::hash::Hash;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ci::{CiCheck, checked_sha, log_id, number_after};
use super::client::{Forge, checked_path};
use super::error::ForgeError;
use super::http::HttpClient;
use super::paging::LIST_LIMIT;
use super::rest::Rest;
use super::types::{
    ForgeRepo, ForgeUser, Issue, Listing, MergeMethod, NewIssue, NewPullRequest, NewRelease,
    PrComment, PrState, PullRequest, PullRequestDetail, RepoComment, Since,
};

const PAGE_SIZE: usize = 100;

pub(crate) struct GitLab<'a, H: HttpClient> {
    pub(super) rest: Rest<'a, H>,
}

impl<'a, H: HttpClient> GitLab<'a, H> {
    pub(crate) fn new(api_base: String, token: &str, http: &'a H) -> Self {
        Self {
            rest: Rest::new(api_base, format!("Bearer {token}"), http),
        }
    }
}

impl<H: HttpClient> GitLab<'_, H> {
    /// Alle Seiten einer Liste. `path` endet auf `?` oder `&`.
    pub(super) fn pages<T: DeserializeOwned, K: Hash + Eq>(
        &self,
        path: &str,
        limit: usize,
        key: impl Fn(&T) -> K,
    ) -> Result<Listing<T>, ForgeError> {
        let path = format!("{path}per_page={PAGE_SIZE}");
        self.rest.numbered(&path, PAGE_SIZE, "", limit, key)
    }
}

/// Projektpfad als URL-kodierte ID (`gruppe/unter/projekt` → `gruppe%2Funter%2Fprojekt`).
/// Der Pfad ist vorher geprüft und enthält nur unkritische Zeichen.
pub(super) fn project_id(repo: &str) -> Result<String, ForgeError> {
    Ok(checked_path(repo, usize::MAX)?.replace('/', "%2F"))
}

impl<H: HttpClient> Forge for GitLab<'_, H> {
    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: RawUser = self.rest.get("/user")?;
        Ok(ForgeUser {
            login: raw.username,
            name: raw.name.filter(|n| !n.is_empty()),
        })
    }

    fn load_repos(&self, limit: usize) -> Result<Listing<ForgeRepo>, ForgeError> {
        let raw = self.pages(
            "/projects?membership=true&order_by=last_activity_at&",
            limit,
            |p: &RawProject| p.path_with_namespace.clone(),
        )?;
        Ok(raw.map(RawProject::into_repo))
    }

    fn create_repo(&self, name: &str) -> Result<ForgeRepo, ForgeError> {
        let raw: RawProject = self.rest.post(
            "/projects",
            &json!({ "name": name, "path": name, "visibility": "private" }),
        )?;
        Ok(raw.into_repo())
    }

    fn load_pull_requests(
        &self,
        repo: &str,
        state: PrState,
        limit: usize,
    ) -> Result<Listing<PullRequest>, ForgeError> {
        let id = project_id(repo)?;
        let state = match state {
            PrState::Open => "opened",
            PrState::Closed => "closed",
            PrState::All => "all",
        };
        let path = format!("/projects/{id}/merge_requests?state={state}&");
        let raw = self.pages(&path, limit, |m: &RawMergeRequest| m.iid)?;
        Ok(raw.map(RawMergeRequest::into_pull))
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let id = project_id(repo)?;
        let body = NewMergeRequest {
            source_branch: &pr.head,
            target_branch: &pr.base,
            title: &pr.title,
            description: &pr.body,
        };
        let raw: RawMergeRequest = self
            .rest
            .post(&format!("/projects/{id}/merge_requests"), &body)?;
        Ok(raw.into_pull())
    }

    fn load_open_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let id = project_id(repo)?;
        let load = |kind: &str| {
            let path = format!("/projects/{id}/{kind}?state=opened&order_by=updated_at&sort=asc&");
            self.pages(&path, limit, |i: &RawItem| i.iid)
        };
        let mut list = load("issues")?.map(|i| i.into_issue(false));
        let merges = load("merge_requests")?.map(|m| m.into_issue(true));
        list.items.extend(merges.items);
        list.truncated |= merges.truncated;
        Ok(list.oldest_first())
    }

    fn newest_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let id = project_id(repo)?;
        let path = format!("/projects/{id}/issues?state=opened&order_by=created_at&sort=desc&");
        let raw = self.pages(&path, limit, |i: &RawItem| i.iid)?;
        Ok(raw.map(|i| i.into_issue(false)))
    }

    /// GitLab kennt Kommentare des ganzen Projekts nur als Ereignisse und
    /// filtert dort nach Tagen.
    fn recent_comments(
        &self,
        repo: &str,
        since: Since,
        limit: usize,
    ) -> Result<Listing<RepoComment>, ForgeError> {
        let id = project_id(repo)?;
        let path = format!(
            "/projects/{id}/events?action=commented&sort=asc&after={}&",
            since.day_before()
        );
        let raw = self.pages(&path, limit, |e: &RawEvent| e.id)?;
        let truncated = raw.truncated;
        Ok(Listing {
            items: raw
                .items
                .into_iter()
                .filter_map(RawEvent::comment)
                .collect(),
            truncated,
        })
    }

    fn add_labels(
        &self,
        repo: &str,
        number: u64,
        is_pull_request: bool,
        labels: &[String],
    ) -> Result<(), ForgeError> {
        let id = project_id(repo)?;
        let _: Value = self.rest.put(
            &format!("/projects/{id}/{}/{number}", kind(is_pull_request)),
            &json!({ "add_labels": labels.join(",") }),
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
        let id = project_id(repo)?;
        let path = format!("/projects/{id}/{}/{number}", kind(is_pull_request));
        if !comment.trim().is_empty() {
            let _: Value = self
                .rest
                .post(&format!("{path}/notes"), &json!({ "body": comment }))?;
        }
        let _: Value = self.rest.put(&path, &json!({ "state_event": "close" }))?;
        Ok(())
    }

    fn comment_on_pull_request(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<(), ForgeError> {
        let id = project_id(repo)?;
        let _: Value = self.rest.post(
            &format!("/projects/{id}/merge_requests/{number}/notes"),
            &json!({ "body": body }),
        )?;
        Ok(())
    }

    fn create_release(&self, repo: &str, release: &NewRelease) -> Result<String, ForgeError> {
        let id = project_id(repo)?;
        let created: Value = self.rest.post(
            &format!("/projects/{id}/releases"),
            &json!({ "tag_name": release.tag, "name": release.name, "description": release.body }),
        )?;
        Ok(created
            .pointer("/_links/self")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    fn ci_checks(&self, repo: &str, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        let id = project_id(repo)?;
        let sha = checked_sha(sha)?;
        let list = self.pages(
            &format!("/projects/{id}/repository/commits/{sha}/statuses?"),
            LIST_LIMIT,
            Value::to_string,
        )?;
        Ok(list
            .items
            .iter()
            .filter_map(|s| {
                let url = s["target_url"].as_str();
                // Jobs von GitLab CI verlinken auf …/-/jobs/<id>.
                let log = url
                    .and_then(|u| number_after(u, "/-/jobs/"))
                    .map(|job| format!("job:{job}"));
                CiCheck::new(
                    s["name"].as_str().unwrap_or_default(),
                    s["status"].as_str().unwrap_or(""),
                    url,
                    log,
                )
            })
            .collect())
    }

    fn ci_log(&self, repo: &str, log: &str) -> Result<String, ForgeError> {
        let id = project_id(repo)?;
        let job = log_id(log, "job")?;
        self.rest
            .get_text(&format!("/projects/{id}/jobs/{job}/trace"))
    }

    fn get_pull_request_detail(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestDetail, ForgeError> {
        let id = project_id(repo)?;
        let raw: RawMergeRequest = self
            .rest
            .get(&format!("/projects/{id}/merge_requests/{number}"))?;
        let raw_notes = self.pages(
            &format!("/projects/{id}/merge_requests/{number}/notes?"),
            LIST_LIMIT,
            |n: &Value| n["id"].to_string(),
        )?;
        let comments_truncated = raw_notes.truncated;
        let comments = raw_notes
            .items
            .into_iter()
            .filter(|n| !n["system"].as_bool().unwrap_or(false))
            .map(|n| PrComment {
                id: n["id"].as_u64().map(|v| v.to_string()).unwrap_or_default(),
                author: n
                    .pointer("/author/username")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                body: n["body"].as_str().unwrap_or_default().to_string(),
                created_at: n["created_at"].as_str().unwrap_or_default().to_string(),
            })
            .collect();
        let body = raw.description.clone().unwrap_or_default();
        let mergeable = raw.merge_status.as_deref().and_then(|s| match s {
            "can_be_merged" => Some(true),
            "cannot_be_merged" => Some(false),
            _ => None,
        });
        Ok(PullRequestDetail {
            pr: raw.into_pull(),
            body,
            mergeable,
            comments,
            comments_truncated,
        })
    }

    fn pull_text(&self, repo: &str, number: u64) -> Result<(String, String), ForgeError> {
        let id = project_id(repo)?;
        let raw: RawMergeRequest = self
            .rest
            .get(&format!("/projects/{id}/merge_requests/{number}"))?;
        let body = raw.description.clone().unwrap_or_default();
        Ok((raw.into_pull().title, body))
    }

    fn rewrite_pull(
        &self,
        repo: &str,
        number: u64,
        title: &str,
        body: &str,
    ) -> Result<(), ForgeError> {
        let id = project_id(repo)?;
        let _: Value = self.rest.put(
            &format!("/projects/{id}/merge_requests/{number}"),
            &json!({ "title": title, "description": body }),
        )?;
        Ok(())
    }

    fn merge_pull_request(
        &self,
        repo: &str,
        number: u64,
        method: MergeMethod,
    ) -> Result<(), ForgeError> {
        let id = project_id(repo)?;
        if method == MergeMethod::Rebase {
            return Err(ForgeError::Unsupported("Rebase-Merge bei GitLab"));
        }
        let _: Value = self.rest.put(
            &format!("/projects/{id}/merge_requests/{number}/merge"),
            &json!({ "squash": method == MergeMethod::Squash }),
        )?;
        Ok(())
    }

    fn create_issue(&self, repo: &str, issue: &NewIssue) -> Result<Issue, ForgeError> {
        let id = project_id(repo)?;
        let mut payload = json!({
            "title": issue.title,
            "description": issue.body,
        });
        if !issue.labels.is_empty() {
            payload["labels"] = json!(issue.labels.join(","));
        }
        let raw: RawItem = self
            .rest
            .post(&format!("/projects/{id}/issues"), &payload)?;
        Ok(raw.into_issue(false))
    }
}

fn kind(is_pull_request: bool) -> &'static str {
    if is_pull_request {
        "merge_requests"
    } else {
        "issues"
    }
}

#[derive(Deserialize)]
struct RawItem {
    iid: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    author: RawAuthor,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    user_notes_count: u64,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    web_url: String,
}

impl RawItem {
    fn into_issue(self, is_pull_request: bool) -> Issue {
        Issue {
            number: self.iid,
            title: self.title,
            body: self.description.unwrap_or_default(),
            labels: self.labels,
            author: self.author.username,
            updated_at: self.updated_at,
            comments: self.user_notes_count,
            is_pull_request,
            draft: self.draft,
            html_url: self.web_url,
        }
    }
}

#[derive(Deserialize)]
struct RawEvent {
    id: u64,
    #[serde(default)]
    note: Option<RawNote>,
}

#[derive(Deserialize)]
struct RawNote {
    id: u64,
    #[serde(default)]
    body: String,
    author: RawAuthor,
    #[serde(default)]
    created_at: String,
    /// Von GitLab selbst geschrieben, z. B. „closed“.
    #[serde(default)]
    system: bool,
    #[serde(default)]
    noteable_type: String,
    #[serde(default)]
    noteable_iid: Option<u64>,
}

impl RawEvent {
    fn comment(self) -> Option<RepoComment> {
        let note = self.note.filter(|n| !n.system)?;
        let mark = if note.noteable_type == "MergeRequest" {
            '!'
        } else {
            '#'
        };
        Some(RepoComment {
            id: note.id,
            on: note
                .noteable_iid
                .map(|n| format!("{mark}{n}"))
                .unwrap_or_default(),
            author: note.author.username,
            body: note.body,
            created_at: note.created_at,
            html_url: String::new(),
        })
    }
}

#[derive(Serialize)]
struct NewMergeRequest<'a> {
    source_branch: &'a str,
    target_branch: &'a str,
    title: &'a str,
    description: &'a str,
}

#[derive(Deserialize)]
struct RawUser {
    username: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawProject {
    path_with_namespace: String,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    http_url_to_repo: String,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    description: Option<String>,
}

impl RawProject {
    fn into_repo(self) -> ForgeRepo {
        ForgeRepo {
            full_name: self.path_with_namespace,
            private: self.visibility.as_deref() != Some("public"),
            default_branch: self.default_branch.unwrap_or_default(),
            clone_url: self.http_url_to_repo,
            html_url: self.web_url,
            description: self.description.filter(|d| !d.is_empty()),
        }
    }
}

#[derive(Deserialize)]
struct RawAuthor {
    username: String,
}

#[derive(Deserialize)]
struct RawMergeRequest {
    iid: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    merge_status: Option<String>,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    work_in_progress: bool,
    author: RawAuthor,
    source_branch: String,
    #[serde(default)]
    sha: Option<String>,
    target_branch: String,
    #[serde(default)]
    web_url: String,
}

impl RawMergeRequest {
    fn into_pull(self) -> PullRequest {
        let state = match self.state.as_str() {
            "opened" => "open",
            "merged" => "merged",
            _ => "closed",
        };
        PullRequest {
            number: self.iid,
            title: self.title,
            state: state.to_string(),
            draft: self.draft || self.work_in_progress,
            author: self.author.username,
            head: self.source_branch,
            sha: self.sha,
            base: self.target_branch,
            html_url: self.web_url,
        }
    }
}
