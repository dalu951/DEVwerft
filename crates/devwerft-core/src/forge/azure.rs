//! Azure DevOps (Services unter dev.azure.com und Azure DevOps Server),
//! REST-API 7.1. Anmeldung mit persönlichem Zugangstoken (PAT) über HTTP Basic
//! mit leerem Benutzernamen. Repositories heißen hier `Projekt/Repository`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use super::ci::{CiStatus, checked_sha};
use super::client::Forge;
use super::error::ForgeError;
use super::http::HttpClient;
use super::rest::Rest;
use super::types::{ForgeRepo, ForgeUser, NewPullRequest, PrState, PullRequest};

const API_VERSION: &str = "api-version=7.1";
const PAGE_SIZE: u32 = 50;
const BRANCH_PREFIX: &str = "refs/heads/";

pub(crate) struct AzureDevOps<'a, H: HttpClient> {
    rest: Rest<'a, H>,
}

impl<'a, H: HttpClient> AzureDevOps<'a, H> {
    /// `org_url` ist z. B. `https://dev.azure.com/organisation` oder bei
    /// Azure DevOps Server `https://tfs.firma.de/tfs/DefaultCollection`.
    pub(crate) fn new(org_url: String, token: &str, http: &'a H) -> Self {
        let basic = STANDARD.encode(format!(":{token}"));
        Self {
            rest: Rest::new(org_url, format!("Basic {basic}"), http),
        }
    }
}

/// Teilt `Projekt/Repository` und kodiert beide Teile für die URL. Azure
/// erlaubt Leerzeichen und Sonderzeichen in Namen, deshalb wird kodiert statt
/// streng gefiltert; Pfad- und Steuerzeichen werden abgelehnt.
fn project_and_repo(full: &str) -> Result<(String, String), ForgeError> {
    let ok = |p: &str| {
        !p.trim().is_empty()
            && p != "."
            && p != ".."
            && !p
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '%'))
    };
    match full.split_once('/') {
        Some((project, repo)) if ok(project) && ok(repo) => {
            Ok((encode_segment(project), encode_segment(repo)))
        }
        _ => Err(ForgeError::InvalidConfig(format!(
            "Ungültiger Repository-Name: {full}"
        ))),
    }
}

/// Prozent-Kodierung eines Pfadsegments (alles außer RFC-3986-„unreserved“).
fn encode_segment(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn branch_name(reference: &str) -> String {
    reference
        .strip_prefix(BRANCH_PREFIX)
        .unwrap_or(reference)
        .to_string()
}

impl<H: HttpClient> Forge for AzureDevOps<'_, H> {
    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: ConnectionData = self.rest.get("/_apis/connectionData")?;
        let user = raw.authenticated_user;
        let login = user
            .properties
            .account
            .map(|a| a.value)
            .filter(|a| !a.is_empty());
        // Ohne gültige Anmeldung meldet Azure einen anonymen Nutzer ohne Konto.
        let Some(login) = login else {
            return Err(ForgeError::Unauthorized);
        };
        Ok(ForgeUser {
            login,
            name: user.provider_display_name.filter(|n| !n.is_empty()),
        })
    }

    fn list_repos(&self) -> Result<Vec<ForgeRepo>, ForgeError> {
        let list: ValueList<RawRepo> = self
            .rest
            .get(&format!("/_apis/git/repositories?{API_VERSION}"))?;
        Ok(list.value.into_iter().map(RawRepo::into_repo).collect())
    }

    fn list_pull_requests(
        &self,
        repo: &str,
        state: PrState,
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let status = match state {
            PrState::Open => "active",
            PrState::Closed | PrState::All => "all",
        };
        let list: ValueList<RawPull> = self.rest.get(&format!(
            "/{project}/_apis/git/repositories/{repo}/pullrequests?searchCriteria.status={status}&$top={PAGE_SIZE}&{API_VERSION}"
        ))?;
        Ok(list
            .value
            .into_iter()
            .map(RawPull::into_pull)
            .filter(|pr| state != PrState::Closed || pr.state != "open")
            .collect())
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let body = NewPull {
            source_ref_name: format!("{BRANCH_PREFIX}{}", pr.head),
            target_ref_name: format!("{BRANCH_PREFIX}{}", pr.base),
            title: &pr.title,
            description: &pr.body,
        };
        let raw: RawPull = self.rest.post(
            &format!("/{project}/_apis/git/repositories/{repo}/pullrequests?{API_VERSION}"),
            &body,
        )?;
        Ok(raw.into_pull())
    }

    fn ci_status(&self, repo: &str, sha: &str) -> Result<CiStatus, ForgeError> {
        let (project, repo) = project_and_repo(repo)?;
        let sha = checked_sha(sha)?;
        let list: ValueList<serde_json::Value> = self.rest.get(&format!(
            "/{project}/_apis/git/repositories/{repo}/commits/{sha}/statuses?latestOnly=true&{API_VERSION}"
        ))?;
        Ok(CiStatus::summarize(list.value.iter().map(|s| {
            (s["state"].as_str().unwrap_or(""), s["targetUrl"].as_str())
        })))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewPull<'a> {
    source_ref_name: String,
    target_ref_name: String,
    title: &'a str,
    description: &'a str,
}

#[derive(Deserialize)]
struct ValueList<T> {
    #[serde(default = "Vec::new")]
    value: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionData {
    authenticated_user: RawIdentity,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIdentity {
    #[serde(default)]
    provider_display_name: Option<String>,
    #[serde(default)]
    properties: IdentityProperties,
}

#[derive(Deserialize, Default)]
struct IdentityProperties {
    #[serde(rename = "Account", default)]
    account: Option<TypedValue>,
}

#[derive(Deserialize)]
struct TypedValue {
    #[serde(rename = "$value", default)]
    value: String,
}

#[derive(Deserialize, Default)]
struct RawProject {
    #[serde(default)]
    name: String,
    #[serde(default)]
    visibility: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRepo {
    name: String,
    #[serde(default)]
    project: RawProject,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    remote_url: String,
    #[serde(default)]
    web_url: String,
}

impl RawRepo {
    fn into_repo(self) -> ForgeRepo {
        ForgeRepo {
            full_name: format!("{}/{}", self.project.name, self.name),
            private: self.project.visibility.as_deref() != Some("public"),
            default_branch: self
                .default_branch
                .map(|b| branch_name(&b))
                .unwrap_or_default(),
            clone_url: self.remote_url,
            html_url: self.web_url,
            description: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCreator {
    #[serde(default)]
    display_name: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawPullRepo {
    #[serde(default)]
    web_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPull {
    pull_request_id: u64,
    title: String,
    status: String,
    #[serde(default)]
    is_draft: bool,
    created_by: RawCreator,
    source_ref_name: String,
    target_ref_name: String,
    #[serde(default)]
    repository: RawPullRepo,
}

impl RawPull {
    fn into_pull(self) -> PullRequest {
        let state = match self.status.as_str() {
            "active" => "open",
            "completed" => "merged",
            _ => "closed",
        };
        let html_url = if self.repository.web_url.is_empty() {
            String::new()
        } else {
            format!(
                "{}/pullrequest/{}",
                self.repository.web_url, self.pull_request_id
            )
        };
        PullRequest {
            number: self.pull_request_id,
            title: self.title,
            state: state.to_string(),
            draft: self.is_draft,
            author: self.created_by.display_name,
            head: branch_name(&self.source_ref_name),
            base: branch_name(&self.target_ref_name),
            html_url,
        }
    }
}
