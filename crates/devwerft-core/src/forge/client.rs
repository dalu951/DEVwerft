//! Gemeinsame Schnittstelle aller Git-Dienste und Auswahl des Adapters.

use super::azure::AzureDevOps;
use super::bitbucket::Bitbucket;
use super::bitbucket_server::BitbucketServer;
use super::ci::{CiCheck, CiStatus};
use super::error::ForgeError;
use super::github::{Dialect, GitHubLike};
use super::gitlab::GitLab;
use super::http::HttpClient;
use super::landing::Landing;
use super::paging::LIST_LIMIT;
use super::talks::Talks;
use super::types::{
    Account, ForgeKind, ForgeRepo, ForgeUser, Issue, Listing, MergeMethod, NewIssue,
    NewPullRequest, NewRelease, PrState, PullRequest, PullRequestDetail, RepoComment, Since,
};

/// Gemeinsame Schnittstelle aller Anbieter.
pub trait Forge: Talks + Landing {
    fn current_user(&self) -> Result<ForgeUser, ForgeError>;

    /// Alle Repositories des Kontos, höchstens `limit`.
    fn load_repos(&self, limit: usize) -> Result<Listing<ForgeRepo>, ForgeError>;

    /// [`Self::load_repos`] mit der üblichen Obergrenze.
    fn list_repos(&self) -> Result<Vec<ForgeRepo>, ForgeError> {
        Ok(self.load_repos(LIST_LIMIT)?.items)
    }

    /// Legt ein leeres, privates Repository im eigenen Bereich an.
    fn create_repo(&self, _name: &str) -> Result<ForgeRepo, ForgeError> {
        Err(ForgeError::Unsupported("Repositories anlegen"))
    }

    /// Pull Requests in diesem Zustand, höchstens `limit`.
    fn load_pull_requests(
        &self,
        repo: &str,
        state: PrState,
        limit: usize,
    ) -> Result<Listing<PullRequest>, ForgeError>;

    /// [`Self::load_pull_requests`] mit der üblichen Obergrenze.
    fn list_pull_requests(
        &self,
        repo: &str,
        state: PrState,
    ) -> Result<Vec<PullRequest>, ForgeError> {
        Ok(self.load_pull_requests(repo, state, LIST_LIMIT)?.items)
    }

    fn create_pull_request(
        &self,
        repo: &str,
        pr: &NewPullRequest,
    ) -> Result<PullRequest, ForgeError>;

    /// Offene Issues und Pull Requests, älteste Änderung zuerst. Führt der Dienst
    /// beide getrennt, gilt `limit` für jede Liste.
    fn load_open_issues(&self, _repo: &str, _limit: usize) -> Result<Listing<Issue>, ForgeError> {
        Err(ForgeError::Unsupported("Issues sortieren"))
    }

    /// [`Self::load_open_issues`] mit der üblichen Obergrenze.
    fn list_open_issues(&self, repo: &str) -> Result<Vec<Issue>, ForgeError> {
        Ok(self.load_open_issues(repo, LIST_LIMIT)?.items)
    }

    /// Die neuesten offenen Issues ohne Pull Requests, höchstens `limit`. Liefert
    /// der Dienst beides gemischt, zählen Pull Requests beim Limit mit.
    fn newest_issues(&self, _repo: &str, _limit: usize) -> Result<Listing<Issue>, ForgeError> {
        Err(ForgeError::Unsupported("Neue Issues"))
    }

    /// Kommentare an Issues und Pull Requests seit einem Zeitpunkt, älteste
    /// zuerst. Dienste, die nur Tage kennen, liefern auch etwas frühere.
    fn recent_comments(
        &self,
        _repo: &str,
        _since: Since,
        _limit: usize,
    ) -> Result<Listing<RepoComment>, ForgeError> {
        Err(ForgeError::Unsupported("Neue Kommentare"))
    }

    /// Kennt der Dienst Labels (bzw. Tags) für Issues und Pull Requests?
    /// Bitbucket hat keine, dort schlägt die Triage nur das Schließen vor.
    fn supports_labels(&self) -> bool {
        true
    }

    /// Fügt Labels hinzu (per Name), vorhandene bleiben.
    fn add_labels(
        &self,
        _repo: &str,
        _number: u64,
        _is_pull_request: bool,
        _labels: &[String],
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported("Labels setzen"))
    }

    /// Schreibt einen Kommentar und schließt danach.
    fn close_with_comment(
        &self,
        _repo: &str,
        _number: u64,
        _is_pull_request: bool,
        _comment: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported("Schließen"))
    }

    /// Schreibt einen allgemeinen Kommentar in einen Pull/Merge Request, z. B. ein Review.
    fn comment_on_pull_request(
        &self,
        _repo: &str,
        _number: u64,
        _body: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported("Kommentare"))
    }

    /// Legt ein Release zu einem schon übertragenen Tag an und gibt dessen Adresse zurück.
    /// Dienste ohne Release-Seiten (Bitbucket, Azure DevOps) prüfen nur, dass der Tag
    /// beim Dienst angekommen ist, und geben die Adresse des Tags zurück; die
    /// Release-Notizen stehen dort in der Tag-Nachricht.
    fn create_release(&self, _repo: &str, _release: &NewRelease) -> Result<String, ForgeError> {
        Err(ForgeError::Unsupported("Release-Seiten"))
    }

    /// Zusammengefasster CI-Status eines Commits (`sha` als volle oder kurze Kennung).
    fn ci_status(&self, repo: &str, sha: &str) -> Result<CiStatus, ForgeError> {
        Ok(CiStatus::from_checks(&self.ci_checks(repo, sha)?))
    }

    /// Die einzelnen Prüfungen eines Commits, mit Protokoll-Kennung, wo der
    /// Dienst Protokolle über die API herausgibt.
    fn ci_checks(&self, _repo: &str, _sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        Err(ForgeError::Unsupported("CI-Prüfungen"))
    }

    /// Lädt das Protokoll einer Prüfung als Text (`log` aus [`CiCheck::log`]).
    fn ci_log(&self, _repo: &str, _log: &str) -> Result<String, ForgeError> {
        Err(ForgeError::Unsupported("CI-Protokolle"))
    }

    /// Detailansicht eines Pull/Merge Requests inkl. Beschreibung und Kommentaren.
    fn get_pull_request_detail(
        &self,
        _repo: &str,
        _number: u64,
    ) -> Result<PullRequestDetail, ForgeError> {
        Err(ForgeError::Unsupported("Pull-Request-Details"))
    }

    /// Titel und Beschreibung eines Pull/Merge Requests.
    fn pull_text(&self, _repo: &str, _number: u64) -> Result<(String, String), ForgeError> {
        Err(ForgeError::Unsupported("Pull-Request-Details"))
    }

    /// Ersetzt Titel und Beschreibung eines Pull/Merge Requests.
    fn rewrite_pull(
        &self,
        _repo: &str,
        _number: u64,
        _title: &str,
        _body: &str,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported("Beschreibung ändern"))
    }

    /// Führt einen Pull/Merge Request zusammen.
    fn merge_pull_request(
        &self,
        _repo: &str,
        _number: u64,
        _method: MergeMethod,
    ) -> Result<(), ForgeError> {
        Err(ForgeError::Unsupported("Merge"))
    }

    /// Legt ein neues Issue an.
    fn create_issue(&self, _repo: &str, _issue: &NewIssue) -> Result<Issue, ForgeError> {
        Err(ForgeError::Unsupported("Issues anlegen"))
    }
}

/// Erstellt den passenden Adapter für ein Konto.
pub fn client_for<'a, H: HttpClient>(
    account: &Account,
    token: &str,
    http: &'a H,
) -> Result<Box<dyn Forge + 'a>, ForgeError> {
    let base = account.base_url.as_deref().map(checked_base).transpose()?;
    Ok(match account.kind {
        ForgeKind::GitHub => {
            let api = match base {
                None => "https://api.github.com".to_string(),
                Some(base) => format!("{base}/api/v3"),
            };
            Box::new(GitHubLike::new(api, token, Dialect::GitHub, http))
        }
        ForgeKind::Gitea => {
            let base = base.ok_or_else(|| {
                ForgeError::InvalidConfig("Gitea/Forgejo braucht eine Basis-URL".into())
            })?;
            Box::new(GitHubLike::new(
                format!("{base}/api/v1"),
                token,
                Dialect::Gitea,
                http,
            ))
        }
        ForgeKind::GitLab => {
            let base = base.unwrap_or_else(|| "https://gitlab.com".to_string());
            Box::new(GitLab::new(format!("{base}/api/v4"), token, http))
        }
        ForgeKind::Bitbucket => {
            if base.is_some() {
                return Err(ForgeError::InvalidConfig(
                    "Eine eigene Adresse gehört zu Bitbucket Data Center. Wähle dort „Bitbucket Data Center“."
                        .into(),
                ));
            }
            let email = account
                .username
                .as_deref()
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .ok_or_else(|| {
                    ForgeError::InvalidConfig(
                        "Bitbucket braucht die E-Mail-Adresse deines Atlassian-Kontos".into(),
                    )
                })?;
            Box::new(Bitbucket::new(email, token, http))
        }
        ForgeKind::BitbucketServer => {
            let base = base.ok_or_else(|| {
                ForgeError::InvalidConfig(
                    "Bitbucket Data Center braucht die Adresse der Instanz".into(),
                )
            })?;
            let username = account
                .username
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .ok_or_else(|| {
                    ForgeError::InvalidConfig(
                        "Bitbucket Data Center braucht deinen Benutzernamen".into(),
                    )
                })?;
            Box::new(BitbucketServer::new(base, username, token, http))
        }
        ForgeKind::AzureDevOps => {
            let base = base.ok_or_else(|| {
                ForgeError::InvalidConfig(
                    "Azure DevOps braucht die Adresse der Organisation, z. B. https://dev.azure.com/name"
                        .into(),
                )
            })?;
            Box::new(AzureDevOps::new(base, token, http))
        }
    })
}

/// Standard-Host eines Dienstes, wenn keine eigene Adresse angegeben ist.
pub fn default_host(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::GitHub => "github.com",
        ForgeKind::Gitea => "gitea",
        ForgeKind::GitLab => "gitlab.com",
        ForgeKind::Bitbucket => "bitbucket.org",
        ForgeKind::BitbucketServer => "bitbucket-server",
        ForgeKind::AzureDevOps => "dev.azure.com",
    }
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

/// Prozent-Kodierung eines Pfadsegments (alles außer RFC-3986-„unreserved“).
pub(crate) fn encode_segment(segment: &str) -> String {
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

/// `owner/name`, beide Teile nur aus sicheren Zeichen.
pub(crate) fn checked_repo(repo: &str) -> Result<&str, ForgeError> {
    checked_path(repo, 2).and_then(|p| {
        if p.split('/').count() == 2 {
            Ok(p)
        } else {
            Err(invalid_repo(repo))
        }
    })
}

/// Pfad aus 2 bis `max_parts` Teilen (GitLab erlaubt verschachtelte Gruppen),
/// jeder Teil nur aus Buchstaben, Ziffern, `-`, `_` und `.`.
pub(crate) fn checked_path(repo: &str, max_parts: usize) -> Result<&str, ForgeError> {
    let ok_part = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let parts: Vec<&str> = repo.split('/').collect();
    if parts.len() >= 2 && parts.len() <= max_parts && parts.iter().all(|p| ok_part(p)) {
        Ok(repo)
    } else {
        Err(invalid_repo(repo))
    }
}

fn invalid_repo(repo: &str) -> ForgeError {
    ForgeError::InvalidConfig(format!("Ungültiger Repository-Name: {repo}"))
}
