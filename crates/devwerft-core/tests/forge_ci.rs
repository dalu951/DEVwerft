//! CI-Status eines Commits bei allen Diensten. Die Antworten folgen den
//! dokumentierten Formaten der jeweiligen REST-API.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{Account, CiState, ForgeError, ForgeKind, client_for};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn github_verbindet_statusmeldungen_und_check_runs() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"state":"success","statuses":[{"state":"success","target_url":"https://ci/1"}]}"#,
        ),
        (
            200,
            r#"{"total_count":2,"check_runs":[
                {"status":"completed","conclusion":"success","html_url":"https://gh/run/1"},
                {"status":"in_progress","conclusion":null,"html_url":"https://gh/run/2"}]}"#,
        ),
    ]);
    let account = Account::new(ForgeKind::GitHub, None, "gh");
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("dalu951/devwerft", SHA)
        .unwrap();

    assert_eq!(status.state, CiState::Pending);
    assert_eq!((status.total, status.pending), (3, 1));
    assert_eq!(
        http.request(0).url,
        format!("https://api.github.com/repos/dalu951/devwerft/commits/{SHA}/status?per_page=100")
    );
    assert_eq!(
        http.request(1).url,
        format!(
            "https://api.github.com/repos/dalu951/devwerft/commits/{SHA}/check-runs?per_page=100"
        )
    );
}

#[test]
fn github_fehlschlag_mit_adresse() {
    let http = FakeHttp::with(vec![
        (200, r#"{"state":"pending","statuses":[]}"#),
        (
            200,
            r#"{"check_runs":[{"status":"completed","conclusion":"failure","html_url":"https://gh/run/9"}]}"#,
        ),
    ]);
    let account = Account::new(ForgeKind::GitHub, None, "gh");
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("a/b", SHA)
        .unwrap();
    assert_eq!(status.state, CiState::Failure);
    assert_eq!(status.url.as_deref(), Some("https://gh/run/9"));
}

#[test]
fn gitea_nutzt_nur_statusmeldungen() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"state":"success","statuses":[{"status":"success","target_url":"https://git/1"}]}"#,
    )]);
    let account = Account::new(
        ForgeKind::Gitea,
        Some("https://git.example.org".into()),
        "g",
    );
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("a/b", SHA)
        .unwrap();
    assert_eq!(status.state, CiState::Success);
    assert_eq!(http.requests.borrow().len(), 1);
    assert_eq!(
        http.request(0).url,
        format!("https://git.example.org/api/v1/repos/a/b/commits/{SHA}/status?limit=50")
    );
}

#[test]
fn gitlab_commit_statuses() {
    let http = FakeHttp::with(vec![(
        200,
        r#"[{"status":"success","target_url":"https://gl/j/1"},{"status":"failed","target_url":"https://gl/j/2"}]"#,
    )]);
    let account = Account::new(ForgeKind::GitLab, None, "gl");
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("gruppe/unter/app", SHA)
        .unwrap();
    assert_eq!(status.state, CiState::Failure);
    assert_eq!(status.url.as_deref(), Some("https://gl/j/2"));
    assert_eq!(
        http.request(0).url,
        format!(
            "https://gitlab.com/api/v4/projects/gruppe%2Funter%2Fapp/repository/commits/{SHA}/statuses?per_page=100"
        )
    );
}

#[test]
fn bitbucket_build_status() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"values":[{"state":"INPROGRESS","url":"https://bb/1"}]}"#,
    )]);
    let account = Account::new(ForgeKind::Bitbucket, None, "bb").with_username("a@b.de");
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("team/app", SHA)
        .unwrap();
    assert_eq!(status.state, CiState::Pending);
    assert_eq!(
        http.request(0).url,
        format!(
            "https://api.bitbucket.org/2.0/repositories/team/app/commit/{SHA}/statuses?pagelen=100"
        )
    );
}

#[test]
fn azure_commit_statuses() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"count":2,"value":[{"state":"succeeded","targetUrl":"https://az/1"},{"state":"notSet"}]}"#,
    )]);
    let account = Account::new(
        ForgeKind::AzureDevOps,
        Some("https://dev.azure.com/werft".into()),
        "az",
    );
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("Mein Projekt/app", SHA)
        .unwrap();
    assert_eq!(status.state, CiState::Success);
    assert_eq!(status.total, 1);
    assert!(http.request(0).url.starts_with(
        "https://dev.azure.com/werft/Mein%20Projekt/_apis/git/repositories/app/commits/"
    ));
}

#[test]
fn keine_pruefungen() {
    let http = FakeHttp::with(vec![
        (200, r#"{"state":"pending","statuses":[]}"#),
        (200, r#"{"total_count":0,"check_runs":[]}"#),
    ]);
    let account = Account::new(ForgeKind::GitHub, None, "gh");
    let status = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("a/b", SHA)
        .unwrap();
    assert_eq!(status.state, CiState::None);
}

#[test]
fn ungueltige_commit_kennung() {
    let http = FakeHttp::default();
    let account = Account::new(ForgeKind::GitHub, None, "gh");
    let err = client_for(&account, "t", &http)
        .unwrap()
        .ci_status("a/b", "../../user")
        .unwrap_err();
    assert!(matches!(err, ForgeError::InvalidConfig(_)));
    assert!(http.requests.borrow().is_empty());
}
