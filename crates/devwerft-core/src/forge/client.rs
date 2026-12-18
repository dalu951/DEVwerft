//! Adapter für GitHub und Gitea/Forgejo. Beide APIs sind für die genutzten
//! Endpunkte fast gleich, Unterschiede stecken in `Dialect`.

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::error::ForgeError;
use super::http::{HttpClient, HttpRequest, Method};
use super::types::{
    Account, ForgeKind, ForgeRepo, ForgeUser, NewPullRequest, PrState, PullRequest,
};

const PAGE_SIZE: u32 = 50;
const USER_AGENT: &str = concat!("Devwerft/", env!("CARGO_PKG_VERSION"));

/// Gemeinsame Schnittstelle aller Anbieter.
pub trait Forge {
    fn current_user(&self) -> Result<ForgeUser, ForgeError>;
    fn list_repos(&self) -> Result<Vec<ForgeRepo>, ForgeError>;
    fn list_pull_requests(
        &self,
        repo: &str,
        state: PrState,
    ) -> Result<Vec<PullRequest>, ForgeError>;
    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError>;
}

/// Erstellt den passenden Adapter für ein Konto.
pub fn client_for<'a, H: HttpClient>(
    account: &Account,
    token: &str,
    http: &'a H,
) -> Result<Box<dyn Forge + 'a>, ForgeError> {
    let (api_base, dialect) = match account.kind {
        ForgeKind::GitHub => match &account.base_url {
            None => ("https://api.github.com".to_string(), Dialect::GitHub),
            Some(base) => (format!("{}/api/v3", checked_base(base)?), Dialect::GitHub),
        },
        ForgeKind::Gitea => {
            let base = account.base_url.as_deref().ok_or_else(|| {
                ForgeError::InvalidConfig("Gitea/Forgejo braucht eine Basis-URL".into())
            })?;
            (format!("{}/api/v1", checked_base(base)?), Dialect::Gitea)
        }
    };
    let auth = match dialect {
        Dialect::GitHub => format!("Bearer {token}"),
        Dialect::Gitea => format!("token {token}"),
    };
    Ok(Box::new(RestForge {
        api_base,
        auth,
        dialect,
        http,
    }))
}

#[derive(Debug, Clone, Copy)]
enum Dialect {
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

struct RestForge<'a, H: HttpClient> {
    api_base: String,
    auth: String,
    dialect: Dialect,
    http: &'a H,
}

impl<H: HttpClient> Forge for RestForge<'_, H> {
    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        let raw: RawUser = self.get("/user")?;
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
        self.get(&format!(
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
        let raw: Vec<RawPull> = self.get(&path)?;
        Ok(raw.into_iter().map(RawPull::into_pull).collect())
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError> {
        let repo = checked_repo(repo)?;
        let body =
            serde_json::to_string(pr).map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        let raw: RawPull = self.send(Method::Post, &format!("/repos/{repo}/pulls"), Some(body))?;
        Ok(raw.into_pull())
    }
}

impl<H: HttpClient> RestForge<'_, H> {
    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ForgeError> {
        self.send(Method::Get, path, None)
    }

    fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
    ) -> Result<T, ForgeError> {
        let mut headers = vec![
            ("Authorization".to_string(), self.auth.clone()),
            ("Accept".to_string(), "application/json".to_string()),
            ("User-Agent".to_string(), USER_AGENT.to_string()),
        ];
        if body.is_some() {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }
        let url = format!("{}{path}", self.api_base);
        let response = self.http.send(HttpRequest {
            method,
            url,
            headers,
            body,
        })?;
        match response.status {
            200..=299 => serde_json::from_str(&response.body)
                .map_err(|e| ForgeError::InvalidResponse(e.to_string())),
            401 => Err(ForgeError::Unauthorized),
            404 => Err(ForgeError::NotFound),
            status => Err(ForgeError::Api {
                status,
                message: error_message(&response.body),
            }),
        }
    }
}

fn error_message(body: &str) -> String {
    #[derive(Deserialize)]
    struct Message {
        message: String,
    }
    serde_json::from_str::<Message>(body)
        .map(|m| m.message)
        .unwrap_or_else(|_| body.chars().take(200).collect())
}

/// Nur HTTPS, außer für lokale Testinstanzen. Ein abschließender Schrägstrich wird entfernt.
fn checked_base(base: &str) -> Result<String, ForgeError> {
    let base = base.trim().trim_end_matches('/');
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|prefix| {
            base == *prefix
                || base.starts_with(&format!("{prefix}:"))
                || base.starts_with(&format!("{prefix}/"))
        });
    if base.starts_with("https://") || local {
        Ok(base.to_string())
    } else {
        Err(ForgeError::InvalidConfig(format!(
            "Nur https:// ist erlaubt: {base}"
        )))
    }
}

/// `owner/name`, beide Teile nur aus sicheren Zeichen.
fn checked_repo(repo: &str) -> Result<&str, ForgeError> {
    let ok_part = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let mut parts = repo.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(owner), Some(name), None) if ok_part(owner) && ok_part(name) => Ok(repo),
        _ => Err(ForgeError::InvalidConfig(format!(
            "Ungültiger Repository-Name: {repo}"
        ))),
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
