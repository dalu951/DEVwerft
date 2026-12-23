use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForgeKind {
    GitHub,
    /// Gitea und Forgejo teilen sich die API.
    Gitea,
    #[serde(rename = "gitlab")]
    GitLab,
    /// Bitbucket Cloud (bitbucket.org).
    Bitbucket,
    /// Bitbucket Data Center (früher Bitbucket Server), selbst gehostet.
    #[serde(rename = "bitbucket-server")]
    BitbucketServer,
    /// Azure DevOps Services und Azure DevOps Server.
    #[serde(rename = "azure-devops")]
    AzureDevOps,
}

/// Ein verbundenes Konto. Das Token liegt nie hier, sondern im Schlüsselbund.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub kind: ForgeKind,
    /// Basis-URL der Instanz, z. B. `https://git.example.org`. Bei GitHub.com leer.
    pub base_url: Option<String>,
    /// Anmeldename, falls der Dienst ihn zusätzlich zum Token braucht
    /// (Bitbucket Cloud: E-Mail-Adresse des Atlassian-Kontos;
    /// Bitbucket Data Center: Benutzername).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

impl Account {
    pub fn new(kind: ForgeKind, base_url: Option<String>, id: &str) -> Self {
        Self {
            id: id.to_string(),
            kind,
            base_url,
            username: None,
        }
    }

    pub fn with_username(mut self, username: &str) -> Self {
        self.username = Some(username.to_string());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ForgeUser {
    pub login: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRepo {
    pub full_name: String,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub default_branch: String,
    #[serde(default)]
    pub clone_url: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrState {
    Open,
    Closed,
    All,
}

impl PrState {
    pub fn as_str(self) -> &'static str {
        match self {
            PrState::Open => "open",
            PrState::Closed => "closed",
            PrState::All => "all",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub draft: bool,
    pub author: String,
    pub head: String,
    pub base: String,
    pub html_url: String,
    /// Neuester Commit, für den Stand der CI. Nennt nicht jede Antwort.
    pub sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPullRequest {
    pub title: String,
    pub head: String,
    pub base: String,
    pub body: String,
}

/// Eine Liste vom Dienst. `truncated` heißt: Dort gibt es noch mehr Einträge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listing<T> {
    pub items: Vec<T>,
    pub truncated: bool,
}

impl<T> Listing<T> {
    pub(crate) fn map<U>(self, f: impl FnMut(T) -> U) -> Listing<U> {
        Listing {
            items: self.items.into_iter().map(f).collect(),
            truncated: self.truncated,
        }
    }
}

impl Listing<Issue> {
    /// Älteste Änderung zuerst.
    pub(crate) fn oldest_first(mut self) -> Self {
        self.items.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
        self
    }
}

/// Ein offenes Issue oder ein Pull/Merge Request, für das Sortieren.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub author: String,
    /// Letzte Änderung als RFC-3339-Zeitstempel.
    pub updated_at: String,
    pub comments: u64,
    pub is_pull_request: bool,
    pub draft: bool,
    pub html_url: String,
}

/// Ein Release beim Dienst zu einem vorhandenen Tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewRelease {
    pub tag: String,
    pub name: String,
    pub body: String,
}

/// Wie ein Pull/Merge Request zusammengeführt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

/// Ein Kommentar in einem Pull/Merge Request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrComment {
    pub id: String,
    pub author: String,
    pub body: String,
    pub created_at: String,
}

/// Vollständige Detailansicht eines Pull/Merge Requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequestDetail {
    pub pr: PullRequest,
    pub body: String,
    pub mergeable: Option<bool>,
    pub comments: Vec<PrComment>,
    /// Es gibt mehr Kommentare, als geladen wurden.
    pub comments_truncated: bool,
}

/// Eingabe zum Anlegen eines neuen Issues.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewIssue {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub labels: Vec<String>,
}

/// Ein Inline-Review-Kommentar an einer Datei-Zeile eines Pull Requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineComment {
    pub path: String,
    pub line: u32,
    pub body: String,
}
