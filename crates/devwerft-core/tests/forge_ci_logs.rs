//! Einzelne CI-Prüfungen und ihre Protokolle bei allen Diensten (CI-Wächter,
//! ADR-0025). Die Antworten folgen den dokumentierten REST-Formaten.

mod common;

use common::FakeHttp;
use devwerft_core::forge::{Account, CiState, ForgeKind, client_for};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn github_actions_jobs_haben_protokolle() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"statuses":[{"context":"ci/extern","state":"failure","target_url":"https://ext/1"}]}"#,
        ),
        (
            200,
            r#"{"check_runs":[
              {"id":555,"name":"test","status":"completed","conclusion":"failure",
               "html_url":"https://github.com/a/b/actions/runs/1/job/555","app":{"slug":"github-actions"}},
              {"id":777,"name":"Codecov","status":"completed","conclusion":"success",
               "html_url":"https://codecov","app":{"slug":"codecov"}}]}"#,
        ),
        (200, "2026-12-19T07:00:00.000Z error: boom\n"),
    ]);
    let account = Account::new(ForgeKind::GitHub, None, "gh");
    let forge = client_for(&account, "t", &http).unwrap();
    let checks = forge.ci_checks("a/b", SHA).unwrap();
    assert_eq!(checks.len(), 3);
    assert_eq!(checks[0].name, "ci/extern");
    assert_eq!(checks[0].log, None);
    assert_eq!(checks[1].name, "test");
    assert_eq!(checks[1].state, CiState::Failure);
    assert_eq!(checks[1].log.as_deref(), Some("job:555"));
    assert_eq!(checks[2].log, None, "nur Actions-Jobs haben Protokolle");

    let log = forge.ci_log("a/b", "job:555").unwrap();
    assert!(log.contains("error: boom"));
    let req = http.request(2);
    assert_eq!(
        req.url,
        "https://api.github.com/repos/a/b/actions/jobs/555/logs"
    );
    assert!(
        req.headers
            .iter()
            .any(|(k, v)| k == "Accept" && v.starts_with("text/plain"))
    );
    assert!(forge.ci_log("a/b", "build:1").is_err());
    assert!(forge.ci_log("../x", "job:1").is_err());
}

#[test]
fn gitea_findet_job_zum_status() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"statuses":[
              {"context":"CI / test (push)","status":"failure","target_url":"/a/b/actions/runs/3/jobs/1"},
              {"context":"CI / lint (push)","status":"success","target_url":"/a/b/actions/runs/3/jobs/0"}]}"#,
        ),
        (200, r#"{"workflow_runs":[{"id":41}],"total_count":1}"#),
        (
            200,
            r#"{"jobs":[{"id":90,"name":"lint","status":"success"},{"id":91,"name":"test","status":"failure"}]}"#,
        ),
        (200, "FAIL: test_x\n"),
    ]);
    let account = Account::new(
        ForgeKind::Gitea,
        Some("http://localhost:3000".into()),
        "gitea",
    );
    let forge = client_for(&account, "t", &http).unwrap();
    let checks = forge.ci_checks("a/b", SHA).unwrap();
    assert_eq!(checks[0].log.as_deref(), Some("job:91"));
    assert_eq!(checks[1].log, None);
    assert_eq!(
        http.request(1).url,
        format!("http://localhost:3000/api/v1/repos/a/b/actions/runs?head_sha={SHA}&limit=20")
    );
    assert_eq!(forge.ci_log("a/b", "job:91").unwrap(), "FAIL: test_x\n");
    assert_eq!(
        http.request(3).url,
        "http://localhost:3000/api/v1/repos/a/b/actions/jobs/91/logs"
    );
}

#[test]
fn gitea_ohne_actions_api_bleibt_ohne_protokoll() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"statuses":[{"context":"drone","status":"failure","target_url":"https://drone/1"}]}"#,
        ),
        (404, r#"{"message":"not found"}"#),
    ]);
    let account = Account::new(ForgeKind::Gitea, Some("https://git.example".into()), "g");
    let checks = client_for(&account, "t", &http)
        .unwrap()
        .ci_checks("a/b", SHA)
        .unwrap();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].log, None);
}

#[test]
fn bitbucket_pipeline_schritte() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"values":[{"key":"pipe","name":"Pipeline #12 for main","state":"FAILED",
               "url":"https://bitbucket.org/ws/app/pipelines/results/12"}]}"#,
        ),
        (
            200,
            r#"{"values":[{"build_number":13,"uuid":"{aaaa-1}"},{"build_number":12,"uuid":"{bbbb-2}"}]}"#,
        ),
        (
            200,
            r#"{"values":[
              {"uuid":"{cccc-1}","name":"Build","state":{"name":"COMPLETED","result":{"name":"SUCCESSFUL"}}},
              {"uuid":"{dddd-2}","name":"Test","state":{"name":"COMPLETED","result":{"name":"FAILED"}}}]}"#,
        ),
        (200, "npm ERR! test failed\n"),
    ]);
    let mut account = Account::new(ForgeKind::Bitbucket, None, "bb");
    account.username = Some("ich@example.com".into());
    let forge = client_for(&account, "t", &http).unwrap();
    let checks = forge.ci_checks("ws/app", SHA).unwrap();
    assert_eq!(checks[0].log.as_deref(), Some("pipeline:12"));
    let log = forge.ci_log("ws/app", "pipeline:12").unwrap();
    assert_eq!(log, "## Test\nnpm ERR! test failed\n\n");
    assert_eq!(
        http.request(2).url,
        "https://api.bitbucket.org/2.0/repositories/ws/app/pipelines/%7Bbbbb-2%7D/steps?pagelen=100"
    );
    assert_eq!(
        http.request(3).url,
        "https://api.bitbucket.org/2.0/repositories/ws/app/pipelines/%7Bbbbb-2%7D/steps/%7Bdddd-2%7D/log"
    );
}

#[test]
fn azure_build_timeline() {
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"value":[{"state":"failed","context":{"name":"CI","genre":"continuous-integration"},
               "targetUrl":"https://dev.azure.com/org/Proj/_build/results?buildId=88"}]}"#,
        ),
        (
            200,
            r#"{"records":[
              {"type":"Job","name":"Job","result":"failed","log":{"id":1}},
              {"type":"Task","name":"Build","result":"succeeded","log":{"id":2}},
              {"type":"Task","name":"Test","result":"failed","log":{"id":3}}]}"#,
        ),
        (200, "##[error]Tests failed\n"),
    ]);
    let account = Account::new(
        ForgeKind::AzureDevOps,
        Some("https://dev.azure.com/org".into()),
        "az",
    );
    let forge = client_for(&account, "t", &http).unwrap();
    let checks = forge.ci_checks("Proj/app", SHA).unwrap();
    assert_eq!(checks[0].name, "CI");
    assert_eq!(checks[0].log.as_deref(), Some("build:88"));
    let log = forge.ci_log("Proj/app", "build:88").unwrap();
    assert_eq!(log, "## Test\n##[error]Tests failed\n\n");
    assert_eq!(
        http.request(1).url,
        "https://dev.azure.com/org/Proj/_apis/build/builds/88/timeline?api-version=7.1"
    );
    assert_eq!(
        http.request(2).url,
        "https://dev.azure.com/org/Proj/_apis/build/builds/88/logs/3?api-version=7.1"
    );
}

#[test]
fn bitbucket_data_center_build_status() {
    let http = FakeHttp::with(vec![(
        200,
        r#"{"values":[{"key":"JENKINS-1","name":"Jenkins main","state":"FAILED","url":"https://jenkins/1"},
                      {"key":"B","state":"SUCCESSFUL","url":"https://bamboo/2"}],"isLastPage":true}"#,
    )]);
    let mut account = Account::new(
        ForgeKind::BitbucketServer,
        Some("https://bitbucket.firma.test".into()),
        "dc",
    );
    account.username = Some("daniel".into());
    let forge = client_for(&account, "t", &http).unwrap();
    let checks = forge.ci_checks("APP/web", SHA).unwrap();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].name, "Jenkins main");
    assert_eq!(checks[0].state, CiState::Failure);
    assert_eq!(checks[1].name, "B");
    assert_eq!(
        http.request(0).url,
        format!(
            "https://bitbucket.firma.test/rest/api/latest/projects/APP/repos/web/commits/{SHA}/builds?limit=100"
        )
    );
    assert_eq!(
        forge.ci_status("APP/web", SHA).map(|s| s.state).ok(),
        None,
        "keine weitere Antwort vorbereitet"
    );
}
