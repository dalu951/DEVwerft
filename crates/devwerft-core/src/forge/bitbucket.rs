//! Bitbucket Cloud, REST-API 2.0. Anmeldung mit Atlassian-API-Token und der
//! E-Mail-Adresse des Kontos (HTTP Basic), weil App-Passwörter abgeschaltet sind.
//!
//! Issues gibt es bei Bitbucket Cloud seit August 2026 nicht mehr (Atlassian hat
//! sie zugunsten von Jira entfernt), Labels und Release-Seiten gab es nie. Die
//! Triage sortiert deshalb nur offene Pull Requests, und ein Release ist der Tag.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use serde_json::{Value, json};

use super::ci::{CiCheck, CiState, checked_sha, log_id, number_after};
use super::client::{Forge, checked_repo, encode_segment};
use super::error::ForgeError;
use super::http::HttpClient;
use super::paging::LIST_LIMIT;
use super::rest::Rest;
use super::types::{
    ForgeRepo, ForgeUser, Issue, Listing, MergeMethod, NewPullRequest, NewRelease, PrComment,
    PrState, PullRequest, PullRequestDetail,
};

pub(crate) const API_BASE: &str = "https://api.bitbucket.org/2.0";
/// Mehr Pull Requests je Seite erlaubt Bitbucket nicht.
const PAGE_SIZE: usize = 50;

pub(crate) struct Bitbucket<'a, H: HttpClient> {
    pub(super) rest: Rest<'a, H>,
}

impl<'a, H: HttpClient> Bitbucket<'a, H> {
    pub(crate) fn new(email: &str, token: &str, http: &'a H) -> Self {
        let basic = STANDARD.encode(format!("{email}:{token}"));
        Self {
            rest: Rest::new(API_BASE.to_string(), format!("Basic {basic}"), http),
        }
    }
}

impl<H: HttpClient> Forge for Bitbucket<'_, H> {
    fn comment_on_pull_request(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        let _: serde_json::Value = self.rest.post(
            &format!("/repositories/{repo}/pullrequests/{number}/comments"),
            &serde_json::json!({ "content": { "raw": body } }),
        )?;
        Ok(())
    }

    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: RawUser = self.rest.get("/user")?;
        Ok(ForgeUser {
            login: raw.username,
            name: raw.display_name.filter(|n| !n.is_empty()),
        })
    }

    fn load_repos(&self, limit: usize) -> Result<Listing<ForgeRepo>, ForgeError> {
        // Eine Liste über alle Workspaces gibt es seit April 2026 nicht mehr.
        let workspaces = self
            .rest
            .linked(
                "/user/workspaces?pagelen=100",
                LIST_LIMIT,
                |w: &RawAccess| w.workspace.slug.clone(),
            )
            .map_err(|err| match err {
                ForgeError::Api { status: 403, .. } => ForgeError::InvalidConfig(
                    "Das Bitbucket-Token darf deine Workspaces nicht lesen. \
                     Erstelle eines, das zusätzlich „read:workspace:bitbucket“ erlaubt."
                        .into(),
                ),
                other => other,
            })?;
        let mut found: Vec<RawRepo> = Vec::new();
        let mut truncated = workspaces.truncated;
        for access in workspaces.items {
            let left = limit - found.len();
            if left == 0 {
                truncated = true;
                break;
            }
            let list = self.rest.linked(
                &format!(
                    "/repositories/{}?role=member&sort=-updated_on&pagelen=100",
                    encode_segment(&access.workspace.slug)
                ),
                left,
                |r: &RawRepo| r.full_name.clone(),
            )?;
            truncated |= list.truncated;
            found.extend(list.items);
        }
        // Wie bisher: zuletzt geändert zuerst, über alle Workspaces.
        found.sort_by(|a, b| b.updated_on.cmp(&a.updated_on));
        Ok(Listing {
            items: found.into_iter().map(RawRepo::into_repo).collect(),
            truncated,
        })
    }

    fn load_pull_requests(
        &self,
        repo: &str,
        state: PrState,
        limit: usize,
    ) -> Result<Listing<PullRequest>, ForgeError> {
        let repo = checked_repo(repo)?;
        let states = match state {
            PrState::Open => "&state=OPEN",
            PrState::Closed => "&state=MERGED&state=DECLINED&state=SUPERSEDED",
            PrState::All => "&state=OPEN&state=MERGED&state=DECLINED&state=SUPERSEDED",
        };
        let path = format!("/repositories/{repo}/pullrequests?pagelen={PAGE_SIZE}{states}");
        let raw = self.rest.linked(&path, limit, |p: &RawPull| p.id)?;
        Ok(raw.map(RawPull::into_pull))
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let repo = checked_repo(repo)?;
        let body = NewPull {
            title: &pr.title,
            description: &pr.body,
            source: BranchRef::new(&pr.head),
            destination: BranchRef::new(&pr.base),
        };
        let raw: RawPull = self
            .rest
            .post(&format!("/repositories/{repo}/pullrequests"), &body)?;
        Ok(raw.into_pull())
    }

    fn ci_checks(&self, repo: &str, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        let repo = checked_repo(repo)?;
        let sha = checked_sha(sha)?;
        let list = self.rest.linked(
            &format!("/repositories/{repo}/commit/{sha}/statuses?pagelen=100"),
            LIST_LIMIT,
            Value::to_string,
        )?;
        Ok(list
            .items
            .iter()
            .filter_map(|s| {
                let url = s["url"].as_str();
                // Bitbucket Pipelines verlinken auf …/results/<Build-Nummer>.
                let log = url
                    .filter(|u| u.contains("pipelines"))
                    .and_then(|u| number_after(u, "/results/"))
                    .map(|n| format!("pipeline:{n}"));
                let name = s["name"].as_str().or(s["key"].as_str()).unwrap_or_default();
                CiCheck::new(name, s["state"].as_str().unwrap_or(""), url, log)
            })
            .collect())
    }

    /// Protokolle aller fehlgeschlagenen Schritte einer Pipeline.
    fn ci_log(&self, repo: &str, log: &str) -> Result<String, ForgeError> {
        let repo = checked_repo(repo)?;
        let build = log_id(log, "pipeline")?;
        let pipelines: Page<serde_json::Value> = self.rest.get(&format!(
            "/repositories/{repo}/pipelines?sort=-created_on&pagelen=100"
        ))?;
        let uuid = pipelines
            .values
            .iter()
            .find(|p| p["build_number"].as_u64() == Some(build))
            .and_then(|p| p["uuid"].as_str())
            .ok_or(ForgeError::NotFound)?;
        let uuid = braces(uuid)?;
        let steps: Page<serde_json::Value> = self.rest.get(&format!(
            "/repositories/{repo}/pipelines/{uuid}/steps?pagelen=100"
        ))?;
        let mut text = String::new();
        for step in &steps.values {
            let result = step
                .pointer("/state/result/name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if CiState::from_word(result) != Some(CiState::Failure) {
                continue;
            }
            let Some(step_uuid) = step["uuid"].as_str() else {
                continue;
            };
            let step_uuid = braces(step_uuid)?;
            let log = self.rest.get_text(&format!(
                "/repositories/{repo}/pipelines/{uuid}/steps/{step_uuid}/log"
            ))?;
            text.push_str(&format!(
                "## {}\n{log}\n",
                step["name"].as_str().unwrap_or("Schritt")
            ));
        }
        Ok(text)
    }

    fn load_open_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let repo = checked_repo(repo)?;
        let path = format!(
            "/repositories/{repo}/pullrequests?state=OPEN&sort=updated_on&pagelen={PAGE_SIZE}"
        );
        let raw = self.rest.linked(&path, limit, |p: &RawPull| p.id)?;
        Ok(raw.map(RawPull::into_issue).oldest_first())
    }

    fn supports_labels(&self) -> bool {
        false
    }

    fn close_with_comment(
        &self,
        repo: &str,
        number: u64,
        is_pull_request: bool,
        comment: &str,
    ) -> Result<(), ForgeError> {
        if !is_pull_request {
            return Err(ForgeError::Unsupported("Issues"));
        }
        let repo = checked_repo(repo)?;
        let path = format!("/repositories/{repo}/pullrequests/{number}");
        if !comment.trim().is_empty() {
            let _: Value = self.rest.post(
                &format!("{path}/comments"),
                &json!({ "content": { "raw": comment } }),
            )?;
        }
        let _: Value = self.rest.post(&format!("{path}/decline"), &json!({}))?;
        Ok(())
    }

    fn create_release(&self, repo: &str, release: &NewRelease) -> Result<String, ForgeError> {
        let repo = checked_repo(repo)?;
        let tag: Value = self.rest.get(&format!(
            "/repositories/{repo}/refs/tags/{}",
            encode_segment(&release.tag)
        ))?;
        Ok(tag
            .pointer("/links/html/href")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("https://bitbucket.org/{repo}/src/{}", release.tag)))
    }

    fn get_pull_request_detail(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestDetail, ForgeError> {
        let repo = checked_repo(repo)?;
        let raw: RawPull = self
            .rest
            .get(&format!("/repositories/{repo}/pullrequests/{number}"))?;
        let list = self.rest.linked(
            &format!("/repositories/{repo}/pullrequests/{number}/comments?pagelen=100"),
            LIST_LIMIT,
            |c: &Value| c["id"].to_string(),
        )?;
        let comments_truncated = list.truncated;
        let comments = list
            .items
            .into_iter()
            .map(|c| PrComment {
                id: c["id"].as_u64().map(|v| v.to_string()).unwrap_or_default(),
                author: c
                    .pointer("/user/nickname")
                    .or_else(|| c.pointer("/user/display_name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                body: c
                    .pointer("/content/raw")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                created_at: c["created_on"].as_str().unwrap_or_default().to_string(),
            })
            .collect();
        let body = raw.description.clone().unwrap_or_default();
        Ok(PullRequestDetail {
            pr: raw.into_pull(),
            body,
            mergeable: None,
            comments,
            comments_truncated,
        })
    }

    fn merge_pull_request(
        &self,
        repo: &str,
        number: u64,
        method: MergeMethod,
    ) -> Result<(), ForgeError> {
        let repo = checked_repo(repo)?;
        let strategy = match method {
            MergeMethod::Merge => "merge_commit",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "fast_forward",
        };
        let _: Value = self.rest.post(
            &format!("/repositories/{repo}/pullrequests/{number}/merge"),
            &json!({ "merge_strategy": strategy }),
        )?;
        Ok(())
    }
}

#[derive(Serialize)]
struct NewPull<'a> {
    title: &'a str,
    description: &'a str,
    source: BranchRef<'a>,
    destination: BranchRef<'a>,
}

#[derive(Serialize)]
struct BranchRef<'a> {
    branch: BranchName<'a>,
}

#[derive(Serialize)]
struct BranchName<'a> {
    name: &'a str,
}

impl<'a> BranchRef<'a> {
    fn new(name: &'a str) -> Self {
        Self {
            branch: BranchName { name },
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Page<T> {
    #[serde(default = "Vec::new")]
    pub(super) values: Vec<T>,
}

#[derive(Deserialize)]
struct RawUser {
    username: String,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Deserialize, Default)]
struct Href {
    #[serde(default)]
    href: String,
}

#[derive(Deserialize)]
struct NamedHref {
    name: String,
    href: String,
}

#[derive(Deserialize, Default)]
struct RepoLinks {
    #[serde(default)]
    html: Href,
    #[serde(default)]
    clone: Vec<NamedHref>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct RawAccess {
    workspace: RawWorkspace,
}

#[derive(Deserialize)]
struct RawWorkspace {
    slug: String,
}

#[derive(Deserialize)]
struct RawRepo {
    full_name: String,
    #[serde(default)]
    updated_on: String,
    #[serde(default)]
    is_private: bool,
    #[serde(default)]
    mainbranch: Option<Named>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    links: RepoLinks,
}

impl RawRepo {
    fn into_repo(self) -> ForgeRepo {
        let clone_url = self
            .links
            .clone
            .into_iter()
            .find(|l| l.name == "https")
            .map(|l| l.href)
            .unwrap_or_default();
        ForgeRepo {
            full_name: self.full_name,
            private: self.is_private,
            default_branch: self.mainbranch.map(|b| b.name).unwrap_or_default(),
            clone_url,
            html_url: self.links.html.href,
            description: self.description.filter(|d| !d.is_empty()),
        }
    }
}

#[derive(Deserialize)]
struct RawAuthor {
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct RawEnd {
    branch: Named,
    #[serde(default)]
    commit: Option<RawCommit>,
}

#[derive(Deserialize)]
struct RawCommit {
    hash: String,
}

#[derive(Deserialize, Default)]
struct PullLinks {
    #[serde(default)]
    html: Href,
}

#[derive(Deserialize)]
struct RawPull {
    id: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    updated_on: String,
    #[serde(default)]
    comment_count: u64,
    state: String,
    #[serde(default)]
    draft: bool,
    author: RawAuthor,
    source: RawEnd,
    destination: RawEnd,
    #[serde(default)]
    links: PullLinks,
}

impl RawPull {
    fn into_issue(self) -> Issue {
        let body = self.description.clone().unwrap_or_default();
        let updated_at = self.updated_on.clone();
        let comments = self.comment_count;
        let pull = self.into_pull();
        Issue {
            number: pull.number,
            title: pull.title,
            body,
            labels: Vec::new(),
            author: pull.author,
            updated_at,
            comments,
            is_pull_request: true,
            draft: pull.draft,
            html_url: pull.html_url,
        }
    }

    fn into_pull(self) -> PullRequest {
        let state = match self.state.as_str() {
            "OPEN" => "open",
            "MERGED" => "merged",
            _ => "closed",
        };
        PullRequest {
            number: self.id,
            title: self.title,
            state: state.to_string(),
            draft: self.draft,
            author: self
                .author
                .nickname
                .or(self.author.display_name)
                .unwrap_or_default(),
            head: self.source.branch.name,
            sha: self.source.commit.map(|c| c.hash),
            base: self.destination.branch.name,
            html_url: self.links.html.href,
        }
    }
}

/// UUIDs stehen bei Bitbucket in geschweiften Klammern, die in der Adresse
/// kodiert sein müssen.
fn braces(uuid: &str) -> Result<String, ForgeError> {
    let inner = uuid.trim_start_matches('{').trim_end_matches('}');
    if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        Ok(format!("%7B{inner}%7D"))
    } else {
        Err(ForgeError::InvalidResponse(format!(
            "Ungültige UUID: {uuid}"
        )))
    }
}
