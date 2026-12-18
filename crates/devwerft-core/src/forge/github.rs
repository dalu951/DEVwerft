//! GitHub (inkl. Enterprise) und Gitea/Forgejo. Beide APIs sind für die
//! genutzten Endpunkte fast gleich, Unterschiede stecken in `Dialect`.

use serde::Deserialize;

use super::client::{Forge, checked_repo};
use super::error::ForgeError;
use super::http::HttpClient;
use super::rest::Rest;
use super::types::{ForgeRepo, ForgeUser, NewPullRequest, PrState, PullRequest};

const PAGE_SIZE: u32 = 50;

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
}

pub(crate) struct GitHubLike<'a, H: HttpClient> {
    rest: Rest<'a, H>,
    dialect: Dialect,
}

impl<'a, H: HttpClient> GitHubLike<'a, H> {
    pub(crate) fn new(api_base: String, token: &str, dialect: Dialect, http: &'a H) -> Self {
        let auth = match dialect {
            Dialect::GitHub => format!("Bearer {token}"),
            Dialect::Gitea => format!("token {token}"),
        };
        Self {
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

    fn list_repos(&self) -> Result<Vec<ForgeRepo>, ForgeError> {
        let sort = match self.dialect {
            Dialect::GitHub => "&sort=updated",
            Dialect::Gitea => "",
        };
        self.rest.get(&format!(
            "/user/repos?{}={PAGE_SIZE}{sort}",
            self.dialect.page_param()
        ))
    }

    fn list_pull_requests(
        &self,
        repo: &str,
        state: PrState,
    ) -> Result<Vec<PullRequest>, ForgeError> {
        let repo = checked_repo(repo)?;
        let path = format!(
            "/repos/{repo}/pulls?state={}&{}={PAGE_SIZE}",
            state.as_str(),
            self.dialect.page_param()
        );
        let raw: Vec<RawPull> = self.rest.get(&path)?;
        Ok(raw.into_iter().map(RawPull::into_pull).collect())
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
}

#[derive(Deserialize)]
struct RawLogin {
    login: String,
}

#[derive(Deserialize)]
struct RawPull {
    number: u64,
    title: String,
    state: String,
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
            state: self.state,
            draft: self.draft,
            author: self.user.login,
            head: self.head.name,
            base: self.base.name,
            html_url: self.html_url,
        }
    }
}
