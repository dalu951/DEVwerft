//! Bitbucket Data Center (früher Bitbucket Server), REST-API 1.0 unter
//! `<adresse>/rest/api/latest`. Anmeldung mit einem HTTP-Zugangstoken (Bearer).
//!
//! Repositories heißen hier `PROJEKT/repo` (Projektschlüssel und Repository-Slug),
//! persönliche Repositories `~nutzer/repo`. Issues, Labels und Release-Seiten gibt
//! es nicht (Issues liegen in Jira): Die Triage sortiert offene Pull Requests, und
//! ein Release ist der Tag.

use serde::Deserialize;
use serde_json::{Value, json};

use super::ci::{CiCheck, checked_sha};
use super::client::{Forge, encode_segment};
use super::error::ForgeError;
use super::http::HttpClient;
use super::paging::LIST_LIMIT;
use super::rest::Rest;
use super::types::{
    ForgeRepo, ForgeUser, Issue, Listing, MergeMethod, NewPullRequest, NewRelease, PrComment,
    PrState, PullRequest, PullRequestDetail,
};

pub(super) const PAGE_SIZE: usize = 100;

pub(crate) struct BitbucketServer<'a, H: HttpClient> {
    pub(super) rest: Rest<'a, H>,
    base: String,
    pub(super) username: String,
}

impl<'a, H: HttpClient> BitbucketServer<'a, H> {
    /// `base` ist die Adresse der Instanz, z. B. `https://bitbucket.firma.de`
    /// oder mit Kontextpfad `https://firma.de/bitbucket`.
    pub(crate) fn new(base: String, username: &str, token: &str, http: &'a H) -> Self {
        Self {
            rest: Rest::new(
                format!("{base}/rest/api/latest"),
                format!("Bearer {token}"),
                http,
            ),
            base,
            username: username.to_string(),
        }
    }
}

/// `PROJEKT/repo` → Pfad `/projects/PROJEKT/repos/repo`. Projektschlüssel
/// bestehen aus Buchstaben, Ziffern und `_`, persönliche beginnen mit `~`.
fn repo_path(full: &str) -> Result<(String, String), ForgeError> {
    let invalid = || ForgeError::InvalidConfig(format!("Ungültiger Repository-Name: {full}"));
    let (project, slug) = full.split_once('/').ok_or_else(invalid)?;
    let key = project.strip_prefix('~').unwrap_or(project);
    let key_ok = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    let slug_ok = !slug.is_empty()
        && slug != "."
        && slug != ".."
        && slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !(key_ok && slug_ok) {
        return Err(invalid());
    }
    Ok((project.to_string(), slug.to_string()))
}

impl<H: HttpClient> BitbucketServer<'_, H> {
    pub(super) fn pulls_path(&self, repo: &str) -> Result<(String, String, String), ForgeError> {
        let (project, slug) = repo_path(repo)?;
        Ok((
            format!("/projects/{project}/repos/{slug}/pull-requests"),
            project,
            slug,
        ))
    }
}

impl<H: HttpClient> Forge for BitbucketServer<'_, H> {
    fn comment_on_pull_request(
        &self,
        repo: &str,
        number: u64,
        body: &str,
    ) -> Result<(), ForgeError> {
        let (path, _, _) = self.pulls_path(repo)?;
        let _: Value = self.rest.post(
            &format!("{path}/{number}/comments"),
            &json!({ "text": body }),
        )?;
        Ok(())
    }

    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: RawUser = self
            .rest
            .get(&format!("/users/{}", encode_segment(&self.username)))?;
        Ok(ForgeUser {
            login: raw.slug.filter(|s| !s.is_empty()).unwrap_or(raw.name),
            name: raw.display_name.filter(|n| !n.is_empty()),
        })
    }

    fn load_repos(&self, limit: usize) -> Result<Listing<ForgeRepo>, ForgeError> {
        let raw = self.rest.started(
            &format!("/repos?limit={PAGE_SIZE}"),
            limit,
            |r: &RawRepo| (r.project.key.clone(), r.slug.clone()),
        )?;
        Ok(raw.map(RawRepo::into_repo))
    }

    fn load_pull_requests(
        &self,
        repo: &str,
        state: PrState,
        limit: usize,
    ) -> Result<Listing<PullRequest>, ForgeError> {
        let (path, _, _) = self.pulls_path(repo)?;
        let filter = match state {
            PrState::Open => "OPEN",
            PrState::Closed | PrState::All => "ALL",
        };
        let path = format!("{path}?state={filter}&limit={PAGE_SIZE}");
        let raw = self.rest.started(&path, limit, |p: &RawPull| p.id)?;
        let mut list = raw.map(RawPull::into_pull);
        list.items
            .retain(|pr| state != PrState::Closed || pr.state != "open");
        Ok(list)
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let (path, project, slug) = self.pulls_path(repo)?;
        let side = |branch: &str| {
            json!({
                "id": format!("refs/heads/{branch}"),
                "repository": { "slug": slug, "project": { "key": project } }
            })
        };
        let body = json!({
            "title": pr.title,
            "description": pr.body,
            "fromRef": side(&pr.head),
            "toRef": side(&pr.base),
        });
        let raw: RawPull = self.rest.post(&path, &body)?;
        Ok(raw.into_pull())
    }

    fn load_open_issues(&self, repo: &str, limit: usize) -> Result<Listing<Issue>, ForgeError> {
        let (path, _, _) = self.pulls_path(repo)?;
        let path = format!("{path}?state=OPEN&limit={PAGE_SIZE}");
        let raw = self.rest.started(&path, limit, |p: &RawPull| p.id)?;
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
        let (path, _, _) = self.pulls_path(repo)?;
        let path = format!("{path}/{number}");
        if !comment.trim().is_empty() {
            let _: Value = self
                .rest
                .post(&format!("{path}/comments"), &json!({ "text": comment }))?;
        }
        // Ablehnen braucht die aktuelle Version des Pull Requests.
        let current: RawPull = self.rest.get(&path)?;
        let _: Value = self.rest.post(
            &format!("{path}/decline?version={}", current.version),
            &json!({}),
        )?;
        Ok(())
    }

    fn create_release(&self, repo: &str, release: &NewRelease) -> Result<String, ForgeError> {
        let (project, slug) = repo_path(repo)?;
        let _: Value = self.rest.get(&format!(
            "/projects/{project}/repos/{slug}/tags/{}",
            encode_segment(&release.tag)
        ))?;
        Ok(format!(
            "{}/projects/{project}/repos/{slug}/browse?at={}",
            self.base,
            encode_segment(&format!("refs/tags/{}", release.tag))
        ))
    }

    /// Build-Status eines Commits (Jenkins, Bamboo usw. melden ihn hier). Die
    /// Protokolle liegen beim jeweiligen CI-Server, nicht bei Bitbucket.
    fn ci_checks(&self, repo: &str, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        let (project, slug) = repo_path(repo)?;
        let sha = checked_sha(sha)?;
        let list = self.rest.started(
            &format!("/projects/{project}/repos/{slug}/commits/{sha}/builds?limit={PAGE_SIZE}"),
            LIST_LIMIT,
            Value::to_string,
        )?;
        Ok(list
            .items
            .iter()
            .filter_map(|b| {
                let name = b["name"].as_str().or(b["key"].as_str()).unwrap_or_default();
                CiCheck::new(
                    name,
                    b["state"].as_str().unwrap_or(""),
                    b["url"].as_str(),
                    None,
                )
            })
            .collect())
    }

    fn get_pull_request_detail(
        &self,
        repo: &str,
        number: u64,
    ) -> Result<PullRequestDetail, ForgeError> {
        let (path, _, _) = self.pulls_path(repo)?;
        let raw: RawPull = self.rest.get(&format!("{path}/{number}"))?;
        let activities = self.rest.started(
            &format!("{path}/{number}/activities?limit={PAGE_SIZE}"),
            LIST_LIMIT,
            |a: &Value| a["id"].to_string(),
        )?;
        let comments_truncated = activities.truncated;
        let comments = activities
            .items
            .into_iter()
            .filter(|a| a["action"].as_str() == Some("COMMENTED"))
            .filter_map(|a| {
                let c = a.get("comment")?;
                Some(PrComment {
                    id: c["id"].as_u64().map(|v| v.to_string()).unwrap_or_default(),
                    author: c
                        .pointer("/author/name")
                        .or_else(|| c.pointer("/author/displayName"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    body: c["text"].as_str().unwrap_or_default().to_string(),
                    created_at: rfc3339_from_millis(c["createdDate"].as_i64().unwrap_or_default()),
                })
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
        _method: MergeMethod,
    ) -> Result<(), ForgeError> {
        let (path, _, _) = self.pulls_path(repo)?;
        let current: RawPull = self.rest.get(&format!("{path}/{number}"))?;
        let _: Value = self.rest.post(
            &format!("{path}/{number}/merge?version={}", current.version),
            &json!({}),
        )?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUser {
    name: String,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Deserialize, Default)]
struct Link {
    #[serde(default)]
    href: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Default)]
struct Links {
    #[serde(default, rename = "self")]
    own: Vec<Link>,
    #[serde(default)]
    clone: Vec<Link>,
}

#[derive(Deserialize, Default)]
struct RawProject {
    #[serde(default)]
    key: String,
}

#[derive(Deserialize)]
struct RawRepo {
    slug: String,
    #[serde(default)]
    project: RawProject,
    #[serde(default)]
    public: bool,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    links: Links,
}

impl RawRepo {
    fn into_repo(self) -> ForgeRepo {
        let clone_url = self
            .links
            .clone
            .iter()
            .find(|l| l.name == "http")
            .map(|l| l.href.clone())
            .unwrap_or_default();
        ForgeRepo {
            full_name: format!("{}/{}", self.project.key, self.slug),
            private: !self.public,
            default_branch: String::new(),
            clone_url,
            html_url: self
                .links
                .own
                .into_iter()
                .next()
                .map(|l| l.href)
                .unwrap_or_default(),
            description: self.description.filter(|d| !d.is_empty()),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawPerson {
    #[serde(default)]
    name: String,
    #[serde(default)]
    display_name: String,
}

#[derive(Deserialize, Default)]
struct RawAuthor {
    #[serde(default)]
    user: RawPerson,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRef {
    display_id: String,
    #[serde(default)]
    latest_commit: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawProps {
    #[serde(default)]
    comment_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPull {
    id: u64,
    #[serde(default)]
    version: i64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    author: RawAuthor,
    from_ref: RawRef,
    to_ref: RawRef,
    /// Millisekunden seit 1970.
    #[serde(default)]
    updated_date: i64,
    #[serde(default)]
    properties: RawProps,
    #[serde(default)]
    links: Links,
}

impl RawPull {
    fn into_issue(self) -> Issue {
        let body = self.description.clone().unwrap_or_default();
        let updated_at = rfc3339_from_millis(self.updated_date);
        let comments = self.properties.comment_count;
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
        let author = if self.author.user.name.is_empty() {
            self.author.user.display_name
        } else {
            self.author.user.name
        };
        PullRequest {
            number: self.id,
            title: self.title,
            state: state.to_string(),
            draft: self.draft,
            author,
            head: self.from_ref.display_id,
            sha: self.from_ref.latest_commit,
            base: self.to_ref.display_id,
            html_url: self
                .links
                .own
                .into_iter()
                .next()
                .map(|l| l.href)
                .unwrap_or_default(),
        }
    }
}

pub(super) fn rfc3339_from_millis(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis)
        .map(|t| t.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default()
}
