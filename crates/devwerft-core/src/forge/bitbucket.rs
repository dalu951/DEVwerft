//! Bitbucket Cloud, REST-API 2.0. Anmeldung mit Atlassian-API-Token und der
//! E-Mail-Adresse des Kontos (HTTP Basic), weil App-Passwörter abgeschaltet sind.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use super::ci::{CiStatus, checked_sha};
use super::client::{Forge, checked_repo};
use super::error::ForgeError;
use super::http::HttpClient;
use super::rest::Rest;
use super::types::{ForgeRepo, ForgeUser, NewPullRequest, PrState, PullRequest};

pub(crate) const API_BASE: &str = "https://api.bitbucket.org/2.0";
const PAGE_SIZE: u32 = 50;

pub(crate) struct Bitbucket<'a, H: HttpClient> {
    rest: Rest<'a, H>,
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
    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: RawUser = self.rest.get("/user")?;
        Ok(ForgeUser {
            login: raw.username,
            name: raw.display_name.filter(|n| !n.is_empty()),
        })
    }

    fn list_repos(&self) -> Result<Vec<ForgeRepo>, ForgeError> {
        let page: Page<RawRepo> = self.rest.get(&format!(
            "/repositories?role=member&sort=-updated_on&pagelen={PAGE_SIZE}"
        ))?;
        Ok(page.values.into_iter().map(RawRepo::into_repo).collect())
    }

    fn list_pull_requests(
        &self,
        repo: &str,
        state: PrState,
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let repo = checked_repo(repo)?;
        let states = match state {
            PrState::Open => "&state=OPEN",
            PrState::Closed => "&state=MERGED&state=DECLINED&state=SUPERSEDED",
            PrState::All => "&state=OPEN&state=MERGED&state=DECLINED&state=SUPERSEDED",
        };
        let page: Page<RawPull> = self.rest.get(&format!(
            "/repositories/{repo}/pullrequests?pagelen={PAGE_SIZE}{states}"
        ))?;
        Ok(page.values.into_iter().map(RawPull::into_pull).collect())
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

    fn ci_status(&self, repo: &str, sha: &str) -> Result<CiStatus, ForgeError> {
        let repo = checked_repo(repo)?;
        let sha = checked_sha(sha)?;
        let page: Page<serde_json::Value> = self.rest.get(&format!(
            "/repositories/{repo}/commit/{sha}/statuses?pagelen=100"
        ))?;
        Ok(CiStatus::summarize(page.values.iter().map(|s| {
            (s["state"].as_str().unwrap_or(""), s["url"].as_str())
        })))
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
struct Page<T> {
    #[serde(default = "Vec::new")]
    values: Vec<T>,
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
struct RawRepo {
    full_name: String,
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
            base: self.destination.branch.name,
            html_url: self.links.html.href,
        }
    }
}
