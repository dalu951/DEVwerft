//! GitLab (gitlab.com und selbst gehostet), REST-API v4. Merge Requests werden
//! auf die gemeinsamen Pull-Request-Typen abgebildet.

use serde::{Deserialize, Serialize};

use super::client::{Forge, checked_path};
use super::error::ForgeError;
use super::http::HttpClient;
use super::rest::Rest;
use super::types::{ForgeRepo, ForgeUser, NewPullRequest, PrState, PullRequest};

const PAGE_SIZE: u32 = 50;

pub(crate) struct GitLab<'a, H: HttpClient> {
    rest: Rest<'a, H>,
}

impl<'a, H: HttpClient> GitLab<'a, H> {
    pub(crate) fn new(api_base: String, token: &str, http: &'a H) -> Self {
        Self {
            rest: Rest::new(api_base, format!("Bearer {token}"), http),
        }
    }
}

/// Projektpfad als URL-kodierte ID (`gruppe/unter/projekt` → `gruppe%2Funter%2Fprojekt`).
/// Der Pfad ist vorher geprüft und enthält nur unkritische Zeichen.
fn project_id(repo: &str) -> Result<String, ForgeError> {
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

    fn list_repos(&self) -> Result<Vec<ForgeRepo>, ForgeError> {
        let raw: Vec<RawProject> = self.rest.get(&format!(
            "/projects?membership=true&order_by=last_activity_at&per_page={PAGE_SIZE}"
        ))?;
        Ok(raw.into_iter().map(RawProject::into_repo).collect())
    }

    fn list_pull_requests(
        &self,
        repo: &str,
        state: PrState,
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let id = project_id(repo)?;
        let state = match state {
            PrState::Open => "opened",
            PrState::Closed => "closed",
            PrState::All => "all",
        };
        let raw: Vec<RawMergeRequest> = self.rest.get(&format!(
            "/projects/{id}/merge_requests?state={state}&per_page={PAGE_SIZE}"
        ))?;
        Ok(raw.into_iter().map(RawMergeRequest::into_pull).collect())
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
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    work_in_progress: bool,
    author: RawAuthor,
    source_branch: String,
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
            base: self.target_branch,
            html_url: self.web_url,
        }
    }
}
