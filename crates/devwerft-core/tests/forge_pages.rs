//! Lange Listen: Eine Attrappe je Dienst hält 120 Repositories, 120 Pull Requests
//! und 120 Issues und gibt sie nur seitenweise heraus, so wie das Original blättert.

use std::cell::RefCell;

use devwerft_core::forge::{
    Account, Forge, ForgeError, ForgeKind, HttpClient, HttpRequest, HttpResponse, PrState,
    client_for,
};
use serde_json::{Value, json};

const TOTAL: usize = 120;

struct Service {
    kind: ForgeKind,
    log: RefCell<Vec<String>>,
}

fn param(url: &str, name: &str) -> Option<usize> {
    url.split(['?', '&'])
        .skip(1)
        .find_map(|p| p.strip_prefix(name)?.strip_prefix('=')?.parse().ok())
}

fn slice(all: &[Value], start: usize, size: usize) -> Vec<Value> {
    all.iter().skip(start).take(size).cloned().collect()
}

impl Service {
    fn new(kind: ForgeKind) -> Self {
        Self {
            kind,
            log: RefCell::default(),
        }
    }

    fn account(&self) -> Account {
        let base = match self.kind {
            ForgeKind::GitHub | ForgeKind::GitLab | ForgeKind::Bitbucket => None,
            ForgeKind::AzureDevOps => Some("https://dev.azure.com/werft".to_string()),
            _ => Some("https://git.example.org".to_string()),
        };
        Account::new(self.kind, base, "k").with_username("daniel")
    }

    fn with<T>(&self, work: impl FnOnce(&dyn Forge) -> T) -> T {
        work(client_for(&self.account(), "t", self).unwrap().as_ref())
    }

    fn repo(&self, n: usize) -> Value {
        match self.kind {
            ForgeKind::GitLab => json!({"path_with_namespace": format!("w/r{n}")}),
            ForgeKind::BitbucketServer => json!({"slug": format!("r{n}"), "project": {"key": "W"}}),
            ForgeKind::AzureDevOps => json!({"name": format!("r{n}"), "project": {"name": "W"}}),
            _ => json!({"full_name": format!("w/r{n}"), "updated_on": format!("{n:04}")}),
        }
    }

    fn pull(&self, n: usize) -> Value {
        match self.kind {
            ForgeKind::GitLab => json!({"iid": n, "title": "t", "state": "opened",
                "author": {"username": "a"}, "source_branch": "h", "target_branch": "b"}),
            ForgeKind::Bitbucket => json!({"id": n, "title": "t", "state": "OPEN", "author": {},
                "source": {"branch": {"name": "h"}}, "destination": {"branch": {"name": "b"}}}),
            ForgeKind::BitbucketServer => json!({"id": n, "title": "t", "state": "OPEN",
                "fromRef": {"displayId": "h"}, "toRef": {"displayId": "b"}}),
            ForgeKind::AzureDevOps => json!({"pullRequestId": n, "title": "t", "status": "active",
                "createdBy": {}, "sourceRefName": "refs/heads/h", "targetRefName": "refs/heads/b"}),
            _ => json!({"number": n, "title": "t", "state": "open", "user": {"login": "a"},
                "head": {"ref": "h"}, "base": {"ref": "b"}}),
        }
    }

    fn items(&self, path: &str) -> Vec<Value> {
        let one: Box<dyn Fn(usize) -> Value> = if path.contains("/issues") {
            Box::new(|n| {
                json!({"number": n, "iid": n, "title": "t", "user": {"login": "a"},
                       "author": {"username": "a"}})
            })
        } else if path.contains("pull") || path.contains("merge_requests") {
            Box::new(|n| self.pull(n))
        } else if path.contains("status") {
            Box::new(|n| json!({"context": format!("ci{n}"), "state": "success"}))
        } else {
            Box::new(|n| self.repo(n))
        };
        (1..=TOTAL).map(one).collect()
    }
}

impl HttpClient for Service {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let url = request.url.as_str();
        self.log.borrow_mut().push(url.to_string());
        let path = url.split('?').next().unwrap();
        let answer = |v: Value| HttpResponse::new(200, v.to_string());
        Ok(match self.kind {
            ForgeKind::GitHub | ForgeKind::GitLab | ForgeKind::Gitea => {
                // Gitea kürzt größere Wünsche still auf 50.
                let max = if self.kind == ForgeKind::Gitea {
                    50
                } else {
                    100
                };
                let size = param(url, "per_page").or(param(url, "limit")).unwrap_or(20);
                let size = size.min(max);
                let page = param(url, "page").unwrap_or(1);
                let list = slice(&self.items(path), (page - 1) * size, size);
                let rel = if page * size < TOTAL { "next" } else { "prev" };
                let body = if path.ends_with("/status") {
                    json!({"statuses": list})
                } else if path.ends_with("/check-runs") {
                    json!({"check_runs": []})
                } else {
                    json!(list)
                };
                answer(body).with_header(
                    "Link",
                    &format!("<https://boese.example/?page=2>; rel=\"{rel}\""),
                )
            }
            ForgeKind::Bitbucket if path.ends_with("/user/workspaces") => {
                answer(json!({"values": [
                {"workspace": {"slug": "leer"}}, {"workspace": {"slug": "w"}}]}))
            }
            ForgeKind::Bitbucket if path.ends_with("/repositories/leer") => {
                answer(json!({"values": []}))
            }
            ForgeKind::Bitbucket => {
                let size = param(url, "pagelen").unwrap_or(10);
                let page = param(url, "page").unwrap_or(1);
                let mut body = json!({"values": slice(&self.items(path), (page - 1) * size, size)});
                if page * size < TOTAL {
                    body["next"] = json!(format!("{path}?pagelen={size}&page={}", page + 1));
                }
                answer(body)
            }
            ForgeKind::BitbucketServer => {
                let size = param(url, "limit").unwrap_or(25);
                let start = param(url, "start").unwrap_or(0);
                let last = start + size >= TOTAL;
                answer(json!({"values": slice(&self.items(path), start, size),
                    "isLastPage": last, "nextPageStart": (!last).then_some(start + size)}))
            }
            ForgeKind::AzureDevOps if path.ends_with("/wiql") => {
                let top = param(url, "$top").unwrap();
                answer(
                    json!({"workItems": (1..=TOTAL.min(top)).map(|n| json!({"id": n}))
                    .collect::<Vec<_>>()}),
                )
            }
            ForgeKind::AzureDevOps if path.ends_with("/workitems") => {
                let ids = url.split("ids=").nth(1).unwrap().split('&').next().unwrap();
                answer(json!({"value": ids.split(',').map(|id| {
                    json!({"id": id.parse::<u64>().unwrap(), "fields": {"System.Title": "t"}})
                }).collect::<Vec<_>>()}))
            }
            ForgeKind::AzureDevOps => {
                let all = self.items(path);
                let size = param(url, "$top").unwrap_or(TOTAL);
                answer(json!({"value": slice(&all, param(url, "$skip").unwrap_or(0), size)}))
            }
        })
    }
}

const ALL: [ForgeKind; 6] = [
    ForgeKind::GitHub,
    ForgeKind::Gitea,
    ForgeKind::GitLab,
    ForgeKind::Bitbucket,
    ForgeKind::BitbucketServer,
    ForgeKind::AzureDevOps,
];

#[test]
fn jeder_dienst_zeigt_alle_120_repositories() {
    for kind in ALL {
        let service = Service::new(kind);
        let repos = service.with(|f| f.list_repos()).unwrap();
        assert_eq!(repos.len(), TOTAL, "{kind:?}");
        let exact = service.with(|f| f.load_repos(TOTAL)).unwrap();
        assert!(!exact.truncated, "{kind:?}");
    }
}

#[test]
fn jeder_dienst_zeigt_alle_120_pull_requests() {
    for kind in ALL {
        let service = Service::new(kind);
        let mut numbers: Vec<u64> = service
            .with(|f| f.list_pull_requests("w/r", PrState::Open))
            .unwrap()
            .iter()
            .map(|p| p.number)
            .collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (1..=TOTAL as u64).collect::<Vec<_>>(), "{kind:?}");
    }
}

#[test]
fn jeder_dienst_zeigt_alle_offenen_eintraege() {
    for kind in ALL {
        let list = Service::new(kind)
            .with(|f| f.load_open_issues("w/r", 1_000))
            .unwrap();
        let expected = match kind {
            // Issues und Pull Requests sind dort getrennte Listen.
            ForgeKind::GitLab | ForgeKind::AzureDevOps => 2 * TOTAL,
            _ => TOTAL,
        };
        assert_eq!(list.items.len(), expected, "{kind:?}");
        assert!(!list.truncated, "{kind:?}");
    }
}

#[test]
fn gekuerzte_listen_sagen_es() {
    for kind in ALL {
        let service = Service::new(kind);
        let repos = service.with(|f| f.load_repos(70)).unwrap();
        assert_eq!((repos.items.len(), repos.truncated), (70, true), "{kind:?}");
        let pulls = service
            .with(|f| f.load_pull_requests("w/r", PrState::Open, 70))
            .unwrap();
        assert_eq!((pulls.items.len(), pulls.truncated), (70, true), "{kind:?}");
        let issues = service.with(|f| f.load_open_issues("w/r", 70)).unwrap();
        assert!(issues.truncated, "{kind:?}");
    }
}

#[test]
fn ci_pruefungen_jenseits_der_ersten_seite_zaehlen_mit() {
    for kind in [ForgeKind::GitHub, ForgeKind::Gitea] {
        let checks = Service::new(kind)
            .with(|f| f.ci_checks("w/r", "abcdef1234"))
            .unwrap();
        assert_eq!(checks.len(), TOTAL, "{kind:?}");
    }
}

#[test]
fn das_token_geht_nie_an_adressen_aus_der_antwort() {
    let service = Service::new(ForgeKind::GitHub);
    service.with(|f| f.list_repos()).unwrap();
    assert!(
        service
            .log
            .borrow()
            .iter()
            .all(|u| u.starts_with("https://api.github.com/"))
    );

    struct Foreign;
    impl HttpClient for Foreign {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
            assert!(request.url.starts_with("https://api.bitbucket.org/2.0/"));
            Ok(HttpResponse::new(
                200,
                r#"{"values":[],"next":"https://api.bitbucket.org.boese.example/2.0/x"}"#,
            ))
        }
    }
    let account = Account::new(ForgeKind::Bitbucket, None, "k").with_username("a@b.de");
    let err = client_for(&account, "t", &Foreign)
        .unwrap()
        .list_pull_requests("w/r", PrState::Open)
        .unwrap_err();
    assert!(matches!(err, ForgeError::InvalidResponse(_)), "{err:?}");
}

/// Ein Dienst, der den Seitenwunsch übergeht, darf keine Endlosschleife auslösen.
#[test]
fn immer_dieselbe_seite_endet() {
    struct Stuck;
    impl HttpClient for Stuck {
        fn send(&self, _: HttpRequest) -> Result<HttpResponse, ForgeError> {
            Ok(HttpResponse::new(200, r#"[{"full_name":"w/r1"}]"#)
                .with_header("link", "<https://x/?page=2>; rel=\"next\""))
        }
    }
    let account = Account::new(ForgeKind::GitHub, None, "k");
    let list = client_for(&account, "t", &Stuck)
        .unwrap()
        .load_repos(1_000)
        .unwrap();
    assert_eq!((list.items.len(), list.truncated), (1, true));
}

/// Eine Liste, wo ein Umschlag mit Feld erwartet wird, ist ein Fehler und kein Absturz.
#[test]
fn eine_antwort_ohne_umschlag_ist_ein_fehler() {
    struct Bare;
    impl HttpClient for Bare {
        fn send(&self, _: HttpRequest) -> Result<HttpResponse, ForgeError> {
            Ok(HttpResponse::new(200, r#"[{"context":"ci"}]"#))
        }
    }
    let account = Account::new(
        ForgeKind::Gitea,
        Some("https://git.example.org".into()),
        "k",
    );
    let err = client_for(&account, "t", &Bare)
        .unwrap()
        .ci_checks("w/r", "abcdef1234")
        .unwrap_err();
    assert!(matches!(err, ForgeError::InvalidResponse(_)), "{err:?}");
}

#[test]
fn bitbucket_ohne_leserecht_fuer_workspaces_erklaert_was_fehlt() {
    struct Denied;
    impl HttpClient for Denied {
        fn send(&self, _: HttpRequest) -> Result<HttpResponse, ForgeError> {
            Ok(HttpResponse::new(403, r#"{"error":{"message":"scope"}}"#))
        }
    }
    let account = Account::new(ForgeKind::Bitbucket, None, "k").with_username("a@b.de");
    let err = client_for(&account, "t", &Denied)
        .unwrap()
        .list_repos()
        .unwrap_err();
    assert!(
        err.to_string().contains("read:workspace:bitbucket"),
        "{err}"
    );
}
