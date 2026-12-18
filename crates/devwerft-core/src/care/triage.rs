//! Issues und Pull Requests sortieren: fehlende Labels vorschlagen und lange
//! liegen gebliebene Einträge finden. Reine Logik, die Dienste liefern die Daten.

use serde::Serialize;

use crate::forge::{Account, ForgeKind, Issue, default_host};

const DAY: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TriageItem {
    pub issue: Issue,
    /// Vorgeschlagene Labels für Einträge ganz ohne Label.
    pub suggested_labels: Vec<String>,
    pub stale: bool,
    /// Tage seit der letzten Änderung.
    pub idle_days: i64,
}

/// Bewertet alle offenen Einträge. `now` in Sekunden seit 1970-01-01 UTC.
pub fn triage(issues: Vec<Issue>, stale_after_days: u32, now: i64) -> Vec<TriageItem> {
    issues
        .into_iter()
        .map(|issue| {
            let idle_days = parse_rfc3339(&issue.updated_at)
                .map(|t| ((now - t) / DAY).max(0))
                .unwrap_or(0);
            let suggested_labels = if issue.labels.is_empty() {
                suggest_labels(&issue)
            } else {
                Vec::new()
            };
            TriageItem {
                stale: idle_days >= i64::from(stale_after_days),
                idle_days,
                suggested_labels,
                issue,
            }
        })
        .collect()
}

/// Label-Vorschläge aus Titel und Text (Deutsch und Englisch). Bei Pull
/// Requests zählt zuerst das Conventional-Commit-Präfix im Titel.
pub fn suggest_labels(issue: &Issue) -> Vec<String> {
    let title = issue.title.to_lowercase();
    if issue.is_pull_request {
        let prefix = title
            .split([':', '(', '!'])
            .next()
            .unwrap_or_default()
            .trim();
        let label = match prefix {
            "feat" => Some("enhancement"),
            "fix" => Some("bug"),
            "docs" => Some("documentation"),
            _ if title.starts_with("chore(deps)") || title.starts_with("build(deps)") => {
                Some("dependencies")
            }
            _ => None,
        };
        if let Some(label) = label {
            return vec![label.to_string()];
        }
    }
    let text = format!("{title}\n{}", issue.body.to_lowercase());
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    // „Tippfehler“ ist kein Programmfehler.
    let bug_text = text.replace("tippfehler", "");
    let mut labels = Vec::new();
    if [
        "bug",
        "fehler",
        "absturz",
        "abgestürzt",
        "crash",
        "error",
        "exception",
        "kaputt",
        "funktioniert nicht",
        "geht nicht",
        "broken",
        "doesn't work",
        "does not work",
        "regression",
    ]
    .iter()
    .any(|w| bug_text.contains(w))
    {
        labels.push("bug");
    } else if has(&[
        "feature",
        "wunsch",
        "vorschlag",
        "request",
        "unterstützung für",
        "support for",
        "wäre schön",
        "would be nice",
        "ermöglichen",
        "allow ",
        "add ",
    ]) {
        labels.push("enhancement");
    }
    if has(&[
        "doku",
        "documentation",
        "readme",
        "tippfehler",
        "typo",
        "anleitung",
    ]) {
        labels.push("documentation");
    }
    if labels.is_empty()
        && (title.trim_end().ends_with('?')
            || has(&["frage", "question", "wie kann ich", "how do i", "how can i"]))
    {
        labels.push("question");
    }
    labels.into_iter().map(String::from).collect()
}

/// Host und Pfad aus einer Remote-Adresse:
/// `https://host/owner/repo.git`, `git@host:owner/repo.git`, `ssh://git@host:22/owner/repo`.
pub fn parse_remote(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    let (host, path) = if let Some(rest) = url.split_once("://").map(|(_, r)| r) {
        let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
        let (host, path) = rest.split_once('/')?;
        (host.split(':').next()?.to_string(), path.to_string())
    } else {
        let rest = url.rsplit_once('@').map_or(url, |(_, r)| r);
        let (host, path) = rest.split_once(':')?;
        (host.to_string(), path.to_string())
    };
    let path = path.trim_matches('/').trim_end_matches(".git").to_string();
    (!host.is_empty() && path.contains('/')).then(|| (host.to_lowercase(), path))
}

/// Das verbundene Konto, dessen Dienst das Remote gehört.
pub fn account_for_remote<'a>(
    accounts: &'a [Account],
    remote_url: &str,
) -> Option<(&'a Account, String)> {
    let (host, path) = parse_remote(remote_url)?;
    accounts
        .iter()
        .find(|a| account_host(a).as_deref() == Some(host.as_str()))
        .map(|a| (a, path))
}

fn account_host(account: &Account) -> Option<String> {
    match &account.base_url {
        Some(base) => {
            let rest = base.split_once("://").map_or(base.as_str(), |(_, r)| r);
            Some(rest.split(['/', ':']).next()?.to_lowercase())
        }
        None if account.kind == ForgeKind::Gitea => None,
        None => Some(default_host(account.kind).to_string()),
    }
}

/// Sekunden seit 1970 aus `JJJJ-MM-TTThh:mm:ss…`; Zeitzone und Bruchteile werden ignoriert,
/// für „Tage ohne Änderung“ genügt das.
fn parse_rfc3339(text: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (
        num(11..13).unwrap_or(0),
        num(14..16).unwrap_or(0),
        num(17..19).unwrap_or(0),
    );
    // Tage seit 1970 nach Howard Hinnant („days_from_civil“).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * DAY + hh * 3600 + mm * 60 + ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(title: &str, body: &str, pr: bool) -> Issue {
        Issue {
            number: 1,
            title: title.into(),
            body: body.into(),
            labels: vec![],
            author: "x".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            comments: 0,
            is_pull_request: pr,
            draft: false,
            html_url: String::new(),
        }
    }

    #[test]
    fn zeitstempel_werden_gelesen() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("2026-12-18T00:00:00Z"), Some(1_797_552_000));
        assert_eq!(
            parse_rfc3339("2024-02-29T12:00:00.123+02:00"),
            Some(1_709_208_000)
        );
        assert_eq!(parse_rfc3339("kaputt"), None);
    }

    #[test]
    fn labels_werden_vorgeschlagen() {
        assert_eq!(
            suggest_labels(&issue("App stürzt ab: Absturz beim Start", "", false)),
            vec!["bug"]
        );
        assert_eq!(
            suggest_labels(&issue("Wunsch: Dunkles Design", "", false)),
            vec!["enhancement"]
        );
        assert_eq!(
            suggest_labels(&issue("Tippfehler in der README", "", false)),
            vec!["documentation"]
        );
        assert_eq!(
            suggest_labels(&issue("Wie richte ich Gitea ein?", "", false)),
            vec!["question"]
        );
        assert_eq!(
            suggest_labels(&issue("feat(git): Push", "", true)),
            vec!["enhancement"]
        );
        assert_eq!(
            suggest_labels(&issue("chore(deps): bump serde", "", true)),
            vec!["dependencies"]
        );
        assert!(suggest_labels(&issue("Aufräumen", "", false)).is_empty());
    }

    #[test]
    fn liegen_gebliebene_eintraege_werden_erkannt() {
        let now = parse_rfc3339("2026-12-18T00:00:00Z").unwrap();
        let mut alt = issue("Alt", "", false);
        alt.updated_at = "2026-09-01T00:00:00Z".into();
        let mut frisch = issue("Neu", "", false);
        frisch.updated_at = "2026-12-10T00:00:00Z".into();
        frisch.labels = vec!["bug".into()];

        let items = triage(vec![alt, frisch], 60, now);
        assert!(items[0].stale);
        assert_eq!(items[0].idle_days, 108);
        assert!(!items[1].stale);
        assert!(items[1].suggested_labels.is_empty());
    }

    #[test]
    fn remote_adressen_werden_zerlegt() {
        let ok = |h: &str, p: &str| Some((h.to_string(), p.to_string()));
        assert_eq!(
            parse_remote("https://github.com/dalu951/DEVwerft.git"),
            ok("github.com", "dalu951/DEVwerft")
        );
        assert_eq!(
            parse_remote("git@gitlab.com:gruppe/unter/projekt.git"),
            ok("gitlab.com", "gruppe/unter/projekt")
        );
        assert_eq!(
            parse_remote("ssh://git@git.example.org:2222/team/app"),
            ok("git.example.org", "team/app")
        );
        assert_eq!(
            parse_remote("https://token@Git.Example.org/team/app/"),
            ok("git.example.org", "team/app")
        );
        assert_eq!(parse_remote("/lokaler/pfad"), None);
    }

    #[test]
    fn konto_passt_zum_remote() {
        let accounts = vec![
            Account::new(
                ForgeKind::Gitea,
                Some("https://git.example.org".into()),
                "git.example.org/ich",
            ),
            Account::new(ForgeKind::GitHub, None, "github.com/ich"),
        ];
        let (konto, pfad) = account_for_remote(&accounts, "git@github.com:ich/app.git").unwrap();
        assert_eq!(konto.id, "github.com/ich");
        assert_eq!(pfad, "ich/app");
        let (konto, _) = account_for_remote(&accounts, "https://git.example.org/team/x").unwrap();
        assert_eq!(konto.kind, ForgeKind::Gitea);
        assert!(account_for_remote(&accounts, "https://gitlab.com/a/b").is_none());
    }
}
