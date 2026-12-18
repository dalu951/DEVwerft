//! Ordnet die Remote-Adresse eines Repositorys einem verbundenen Git-Dienst zu,
//! damit der Ablauf am Ende den Pull Request beim richtigen Konto öffnet.

use crate::forge::{Account, ForgeKind};

/// Host und Pfad einer Remote-Adresse, ohne Benutzer, Port und `.git`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRepo {
    pub host: String,
    pub path: String,
}

/// Versteht `https://host/a/b(.git)`, `ssh://user@host:22/a/b.git` und
/// `user@host:a/b.git`. Alles andere (lokale Pfade, `file://`) gibt `None`.
pub fn parse_remote(url: &str) -> Option<RemoteRepo> {
    let url = url.trim();
    let (authority, path) = if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ssh://"))
        .or_else(|| url.strip_prefix("git://"))
    {
        rest.split_once('/')?
    } else if !url.contains("://") {
        // scp-Schreibweise: [user@]host:pfad
        let (authority, path) = url.split_once(':')?;
        if authority.contains('/') || authority.len() < 2 {
            return None;
        }
        (authority, path)
    } else {
        return None;
    };
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).to_string();
    (!host.is_empty() && path.contains('/')).then_some(RemoteRepo { host, path })
}

/// Der Repository-Name, wie ihn der Adapter des Kontos erwartet, wenn das
/// Remote zu diesem Konto gehört.
pub fn repo_for_account(account: &Account, remote: &RemoteRepo) -> Option<String> {
    let base = account.base_url.as_deref().and_then(parse_base);
    match account.kind {
        ForgeKind::AzureDevOps => azure_repo(base.as_ref()?, remote),
        kind => {
            let host = base
                .as_ref()
                .map(|(host, _)| host.as_str())
                .unwrap_or_else(|| crate::forge::default_host(kind));
            (host == remote.host).then(|| remote.path.clone())
        }
    }
}

/// Host und Pfad einer Basis-URL wie `https://dev.azure.com/org`.
fn parse_base(base: &str) -> Option<(String, String)> {
    let rest = base
        .trim()
        .strip_prefix("https://")
        .or_else(|| base.trim().strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.split(':').next()?.to_ascii_lowercase();
    Some((host, path.trim_matches('/').to_string()))
}

/// Azure DevOps: `org/projekt/_git/repo` (HTTPS) oder `v3/org/projekt/repo`
/// (SSH) wird zu `projekt/repo`, wenn die Organisation passt.
fn azure_repo((host, org): &(String, String), remote: &RemoteRepo) -> Option<String> {
    let parts: Vec<&str> = remote.path.split('/').collect();
    let (remote_org, project, repo) = match (remote.host.as_str(), parts.as_slice()) {
        ("ssh.dev.azure.com", ["v3", o, p, r]) if host == "dev.azure.com" => (*o, *p, *r),
        (h, [o, p, "_git", r]) if h == host => (*o, *p, *r),
        // Alte Adressen: org.visualstudio.com/projekt/_git/repo
        (h, [p, "_git", r]) if h == host => (org.as_str(), *p, *r),
        _ => return None,
    };
    remote_org
        .eq_ignore_ascii_case(org)
        .then(|| format!("{project}/{repo}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(host: &str, path: &str) -> RemoteRepo {
        RemoteRepo {
            host: host.into(),
            path: path.into(),
        }
    }

    #[test]
    fn liest_gaengige_schreibweisen() {
        let gh = Some(remote("github.com", "dalu951/DEVwerft"));
        assert_eq!(parse_remote("https://github.com/dalu951/DEVwerft.git"), gh);
        assert_eq!(
            parse_remote("https://token@github.com/dalu951/DEVwerft"),
            gh
        );
        assert_eq!(parse_remote("git@github.com:dalu951/DEVwerft.git"), gh);
        assert_eq!(
            parse_remote("ssh://git@GitLab.example.org:2222/gruppe/sub/app.git"),
            Some(remote("gitlab.example.org", "gruppe/sub/app"))
        );
        assert_eq!(parse_remote("/home/du/repo"), None);
        assert_eq!(parse_remote("file:///tmp/x"), None);
        assert_eq!(parse_remote("C:/repos/x"), None);
    }

    #[test]
    fn ordnet_konten_zu() {
        let github = Account::new(ForgeKind::GitHub, None, "a");
        let gitea = Account::new(
            ForgeKind::Gitea,
            Some("https://git.example.org/".into()),
            "b",
        );
        let r = remote("github.com", "dalu951/DEVwerft");
        assert_eq!(
            repo_for_account(&github, &r).as_deref(),
            Some("dalu951/DEVwerft")
        );
        assert_eq!(repo_for_account(&gitea, &r), None);
        let own = remote("git.example.org", "team/app");
        assert_eq!(repo_for_account(&gitea, &own).as_deref(), Some("team/app"));
    }

    #[test]
    fn ordnet_azure_devops_zu() {
        let azure = Account::new(
            ForgeKind::AzureDevOps,
            Some("https://dev.azure.com/firma".into()),
            "c",
        );
        let https = parse_remote("https://firma@dev.azure.com/firma/Web/_git/shop").unwrap();
        assert_eq!(
            repo_for_account(&azure, &https).as_deref(),
            Some("Web/shop")
        );
        let ssh = parse_remote("git@ssh.dev.azure.com:v3/firma/Web/shop").unwrap();
        assert_eq!(repo_for_account(&azure, &ssh).as_deref(), Some("Web/shop"));
        let other = parse_remote("https://dev.azure.com/andere/Web/_git/shop").unwrap();
        assert_eq!(repo_for_account(&azure, &other), None);
    }
}
