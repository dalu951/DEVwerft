//! Veröffentlichen: Push mit dem echten `git` in ein lokales Bare-Repository
//! und Release-Seiten bei GitHub und GitLab über den HTTP-Fake.

mod common;

use std::fs;
use std::process::Command;

use common::FakeHttp;
use devwerft_core::care::{GitAuth, SystemGit, create_release, latest_release_tag, push_release};
use devwerft_core::forge::{Account, ForgeError, ForgeKind, Method, NewRelease, client_for};
use devwerft_core::git::Repo;
use tempfile::TempDir;

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn branch_und_tag_landen_im_remote() {
    let server = TempDir::new().unwrap();
    git(server.path(), &["init", "--bare", "-q"]);

    let work = TempDir::new().unwrap();
    let repo = Repo::init(work.path()).unwrap();
    repo.set_identity("Test", "t@example.org").unwrap();
    fs::write(work.path().join("package.json"), "{\"version\": \"0.1.0\"}").unwrap();
    repo.stage(&["package.json"]).unwrap();
    repo.commit("feat: Anfang").unwrap();
    create_release(&repo, "v0.1.0", "2026-12-18").unwrap();
    let branch = repo.info().unwrap().head_branch.unwrap();
    let tag = latest_release_tag(&repo).unwrap().unwrap();
    assert_eq!(tag, "v0.1.0");

    let remote = server.path().to_str().unwrap();
    // Mit Zugangsdaten: der Helper darf einen lokalen Push nicht stören.
    let auth = GitAuth::for_account(ForgeKind::GitHub, "ich", "geheim");
    push_release(&SystemGit, work.path(), remote, &branch, &tag, Some(&auth)).unwrap();

    assert_eq!(git(server.path(), &["tag"]), "v0.1.0");
    let log = git(server.path(), &["log", "--format=%s", &branch]);
    assert!(log.starts_with("chore(release): v0.1.0"));
}

#[test]
fn abgelehnter_push_wird_verstaendlich_gemeldet() {
    let work = TempDir::new().unwrap();
    let repo = Repo::init(work.path()).unwrap();
    repo.set_identity("Test", "t@example.org").unwrap();
    fs::write(work.path().join("a"), "a").unwrap();
    repo.stage(&["a"]).unwrap();
    repo.commit("feat: a").unwrap();
    let branch = repo.info().unwrap().head_branch.unwrap();

    let err = push_release(
        &SystemGit,
        work.path(),
        "/gibt/es/nicht",
        &branch,
        "v1.0.0",
        None,
    )
    .unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn zugangsdaten_erscheinen_nie_in_der_ausgabe() {
    let auth = GitAuth::for_account(ForgeKind::GitLab, "ich", "sehr-geheim");
    assert_eq!(auth.username, "oauth2");
    assert!(!format!("{auth:?}").contains("sehr-geheim"));
    assert_eq!(
        GitAuth::for_account(ForgeKind::Gitea, "ich", "x").username,
        "ich"
    );
    assert_eq!(
        GitAuth::for_account(ForgeKind::Bitbucket, "ich", "x").username,
        "x-bitbucket-api-token-auth"
    );
}

#[test]
fn github_und_gitlab_legen_release_seiten_an() {
    let release = NewRelease {
        tag: "v1.1.0".into(),
        name: "v1.1.0".into(),
        body: "### Neue Funktionen\n\n- Suche".into(),
    };

    let http = FakeHttp::with(vec![(
        201,
        r#"{"html_url": "https://github.com/o/r/releases/tag/v1.1.0"}"#,
    )]);
    let forge = client_for(&Account::new(ForgeKind::GitHub, None, "a"), "t", &http).unwrap();
    let url = forge.create_release("o/r", &release).unwrap();
    assert_eq!(url, "https://github.com/o/r/releases/tag/v1.1.0");
    let req = http.request(0);
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, "https://api.github.com/repos/o/r/releases");
    assert!(req.body.unwrap().contains(r#""tag_name":"v1.1.0""#));

    let http = FakeHttp::with(vec![(
        201,
        r#"{"_links": {"self": "https://gitlab.com/g/p/-/releases/v1.1.0"}}"#,
    )]);
    let forge = client_for(&Account::new(ForgeKind::GitLab, None, "l"), "t", &http).unwrap();
    assert!(
        forge
            .create_release("g/p", &release)
            .unwrap()
            .ends_with("/releases/v1.1.0")
    );
    let body = http.request(0).body.unwrap();
    assert!(body.contains("\"description\":\"### Neue Funktionen"));

    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::Bitbucket, None, "b").with_username("x@example.org");
    let forge = client_for(&account, "t", &http).unwrap();
    assert!(matches!(
        forge.create_release("o/r", &release),
        Err(ForgeError::Unsupported(_))
    ));
}
