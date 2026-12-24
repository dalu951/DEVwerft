//! Eingehende PRs prüfen (ADR-0018): Diff mit dem echten `git` aus einem
//! lokalen Bare-Repository holen, Agentenantwort auswerten, Kommentar bauen,
//! Kommentare über die Adapter zurückschreiben.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::FakeHttp;
use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError};
use devwerft_core::forge::{Account, ForgeKind, Method, PullRequest, client_for};
use devwerft_core::harness::HarnessKind;
use devwerft_core::review::{
    Finding, GitPrSource, Limits, PrDiff, PrSource, Progress, Review, ReviewError, ReviewSettings,
    ReviewStore, Seat, Severity, SkipReason, Verdict, candidates, parse_reply, plan, pr_ref,
    render_comment, review as check,
};
use tempfile::TempDir;

const LIMITS: Limits = Limits {
    part: 80_000,
    parts: 4,
};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn pr(number: u64, head: &str) -> PullRequest {
    PullRequest {
        number,
        title: "Suche hinzufügen".into(),
        state: "open".into(),
        draft: false,
        author: "kollegin".into(),
        head: head.into(),
        base: "main".into(),
        html_url: format!("https://example.org/pr/{number}"),
        sha: None,
    }
}

/// Server (bare) mit `main` und einem PR unter `refs/pull/7/head`, dazu ein
/// Klon, der den PR noch nicht kennt.
fn server_with_pr() -> (TempDir, TempDir, TempDir) {
    let server = TempDir::new().unwrap();
    git(server.path(), &["init", "--bare", "-q", "-b", "main"]);
    let author = TempDir::new().unwrap();
    let a = author.path();
    git(a, &["init", "-q", "-b", "main"]);
    git(a, &["config", "user.email", "t@example.org"]);
    git(a, &["config", "user.name", "Test"]);
    fs::write(a.join("lib.rs"), "fn alt() {}\n").unwrap();
    fs::write(a.join("Cargo.lock"), "alt\n").unwrap();
    git(a, &["add", "."]);
    git(a, &["commit", "-qm", "feat: Anfang"]);
    git(
        a,
        &["remote", "add", "origin", server.path().to_str().unwrap()],
    );
    git(a, &["push", "-q", "origin", "main"]);
    git(a, &["checkout", "-qb", "suche"]);
    fs::write(a.join("lib.rs"), "fn alt() {}\nfn suche() {}\n").unwrap();
    fs::write(a.join("Cargo.lock"), "neu\n").unwrap();
    git(a, &["commit", "-qam", "feat: Suche"]);
    git(
        a,
        &["push", "-q", "origin", "suche:refs/pull/7/head", "suche"],
    );

    let work = TempDir::new().unwrap();
    git(
        work.path(),
        &["clone", "-q", server.path().to_str().unwrap(), "."],
    );
    (server, author, work)
}

#[test]
fn pr_refs_je_dienst() {
    let p = pr(7, "feature/x");
    assert_eq!(pr_ref(ForgeKind::GitHub, &p), "refs/pull/7/head");
    assert_eq!(pr_ref(ForgeKind::Gitea, &p), "refs/pull/7/head");
    assert_eq!(pr_ref(ForgeKind::GitLab, &p), "refs/merge-requests/7/head");
    assert_eq!(
        pr_ref(ForgeKind::BitbucketServer, &p),
        "refs/pull-requests/7/from"
    );
    assert_eq!(pr_ref(ForgeKind::Bitbucket, &p), "refs/heads/feature/x");
    assert_eq!(pr_ref(ForgeKind::AzureDevOps, &p), "refs/heads/feature/x");
}

#[test]
fn holt_den_diff_eines_github_prs_ohne_den_arbeitsordner_zu_aendern() {
    let (_server, author, work) = server_with_pr();
    let head_before = git(work.path(), &["rev-parse", "HEAD"]);
    let source = GitPrSource {
        root: work.path().to_path_buf(),
        remote: "origin".into(),
        auth: None,
    };
    let diff = source.fetch(ForgeKind::GitHub, &pr(7, "suche")).unwrap();

    assert_eq!(diff.head_sha, git(author.path(), &["rev-parse", "HEAD"]));
    assert!(diff.diff.contains("+fn suche() {}"), "{}", diff.diff);
    // Sperrdateien bleiben draußen.
    assert!(!diff.diff.contains("Cargo.lock"));
    let plan = plan(&diff, LIMITS);
    assert_eq!(plan.files, ["lib.rs"]);
    assert_eq!(plan.skipped[0].file, "Cargo.lock");
    assert_eq!(plan.skipped[0].reason, SkipReason::Generated);
    assert_eq!(git(work.path(), &["rev-parse", "HEAD"]), head_before);
    assert_eq!(git(work.path(), &["status", "--porcelain"]), "");
}

#[test]
fn bitbucket_holt_den_quell_branch() {
    let (_server, _author, work) = server_with_pr();
    let source = GitPrSource {
        root: work.path().to_path_buf(),
        remote: "origin".into(),
        auth: None,
    };
    let diff = source.fetch(ForgeKind::Bitbucket, &pr(3, "suche")).unwrap();
    assert!(diff.diff.contains("+fn suche() {}"));
}

#[test]
fn fehlender_pr_und_boese_branchnamen_geben_fehler() {
    let (_server, _author, work) = server_with_pr();
    let source = GitPrSource {
        root: work.path().to_path_buf(),
        remote: "origin".into(),
        auth: None,
    };
    assert!(source.fetch(ForgeKind::GitHub, &pr(99, "x")).is_err());
    assert!(
        source
            .fetch(ForgeKind::Bitbucket, &pr(3, "--upload-pack=evil"))
            .unwrap_err()
            .contains("Ungültiger Branch-Name")
    );
}

#[test]
fn liest_json_auch_aus_codeblock_und_sortiert_nach_schwere() {
    let reply = r#"Hier mein Review:
```json
{"verdict": "comment", "summary": "Solide Änderung.",
 "findings": [
   {"severity": "low", "file": "b.rs", "line": 3, "message": "Name unklar"},
   {"severity": "HIGH", "file": "a.rs", "line": "12", "message": "unwrap kann paniken"},
   {"severity": "medium", "file": "a.rs", "message": "  "}
 ]}
```"#;
    let parsed = parse_reply(reply);
    assert_eq!(parsed.summary, "Solide Änderung.");
    assert_eq!(parsed.findings.len(), 2);
    assert_eq!(parsed.findings[0].severity, Severity::High);
    assert_eq!(parsed.findings[0].line, Some(12));
    // Ein schwerer Befund macht aus „comment“ ein „request-changes“.
    assert_eq!(parsed.verdict, Verdict::RequestChanges);
}

#[test]
fn ohne_befunde_ist_das_urteil_freigabe_und_ohne_json_bleibt_der_text() {
    let ok = parse_reply(r#"{"summary": "Passt.", "findings": []}"#);
    assert_eq!(ok.verdict, Verdict::Approve);
    let text = parse_reply("Alles in Ordnung, keine Befunde.");
    assert_eq!(text.verdict, Verdict::Comment);
    assert_eq!(text.summary, "Alles in Ordnung, keine Befunde.");
    assert!(text.findings.is_empty());
}

fn review() -> Review {
    Review {
        number: 7,
        title: "Suche".into(),
        head_sha: "0123456789abcdef".into(),
        harness: HarnessKind::Claude,
        verdict: Verdict::RequestChanges,
        summary: "Fast fertig.".into(),
        findings: vec![
            Finding {
                severity: Severity::Critical,
                file: "src/db.rs".into(),
                line: Some(40),
                message: "SQL wird aus\nNutzereingabe | zusammengesetzt".into(),
                found_by: None,
                opinion: None,
            },
            Finding {
                severity: Severity::Low,
                file: String::new(),
                line: None,
                message: "Tests fehlen".into(),
                found_by: None,
                opinion: None,
            },
        ],
        reviewed_at: 1,
        posted: false,
        truncated: true,
        hidden: vec![],
        files: vec![],
        skipped: vec![],
        parts: 1,
        reviewers: vec![],
    }
}

#[test]
fn kommentar_ist_markdown_ohne_kaputte_tabelle() {
    let text = render_comment(&review());
    assert!(text.contains("Bitte vor dem Zusammenführen nachbessern"));
    assert!(text.contains("Fast fertig."));
    assert!(text.contains(
        "| 🔴 Kritisch | `src/db.rs:40` | SQL wird aus Nutzereingabe \\| zusammengesetzt |"
    ));
    assert!(text.contains("| 🔵 Hinweis | – | Tests fehlen |"));
    assert!(text.contains("nur der Anfang"));
    assert!(text.contains("Commit 0123456"));
    assert!(text.contains("Claude Code"));
    // ECC bleibt im Hintergrund.
    assert!(!text.contains("ECC"));
}

struct OneShot(Result<AgentReply, FlowError>, Vec<AgentStepCopy>);
#[derive(Debug)]
struct AgentStepCopy {
    read_only: bool,
    prompt: String,
}

impl Agent for OneShot {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        activity("Read", "lib.rs");
        self.1.push(AgentStepCopy {
            read_only: step.read_only,
            prompt: step.prompt.clone(),
        });
        std::mem::replace(&mut self.0, Err(FlowError::Agent("zweimal".into())))
    }
}

fn diff(text: &str) -> PrDiff {
    PrDiff {
        head_sha: "abc1234".into(),
        generated: vec![],
        diff: text.into(),
    }
}

fn check_one(
    agent: &mut dyn Agent,
    harness: HarnessKind,
    number: u64,
    text: &str,
    progress: &mut dyn FnMut(Progress),
) -> Result<Review, ReviewError> {
    let mut seats = [Seat { harness, agent }];
    let plan = plan(&diff(text), LIMITS);
    check(&mut seats, &pr(number, "suche"), &plan, 99, progress)
}

#[test]
fn agent_prueft_nur_lesend_mit_dem_diff_im_auftrag() {
    let mut agent = OneShot(
        Ok(AgentReply {
            success: true,
            summary: r#"{"verdict":"approve","summary":"Gut.","findings":[]}"#.into(),
        }),
        vec![],
    );
    let mut seen = vec![];
    let result = check_one(
        &mut agent,
        HarnessKind::Codex,
        7,
        "+fn suche() {}
",
        &mut |p| {
            if let Progress::Tool { tool, detail } = p {
                seen.push(format!("{tool} {detail}"));
            }
        },
    )
    .unwrap();
    assert_eq!(result.verdict, Verdict::Approve);
    assert_eq!(result.summary, "Gut.");
    assert_eq!(result.head_sha, "abc1234");
    assert_eq!(result.harness, HarnessKind::Codex);
    assert_eq!(result.reviewed_at, 99);
    assert!(agent.1[0].read_only);
    assert!(agent.1[0].prompt.contains("+fn suche() {}"));
    assert!(agent.1[0].prompt.contains("Suche hinzufügen"));
    assert_eq!(seen, vec!["Read lib.rs"]);
}

#[test]
fn leerer_diff_braucht_keinen_agenten_und_fehler_werden_weitergegeben() {
    let mut agent = OneShot(Err(FlowError::Cancelled), vec![]);
    let empty = check_one(&mut agent, HarnessKind::Claude, 1, "", &mut |_| {}).unwrap();
    assert!(empty.summary.contains("keine Änderungen"));
    assert!(agent.1.is_empty());

    let err = check_one(&mut agent, HarnessKind::Claude, 1, "+a\n", &mut |_| {}).unwrap_err();
    assert_eq!(err, ReviewError::Cancelled);

    let mut failing = OneShot(
        Ok(AgentReply {
            success: false,
            summary: "Kontingent aufgebraucht".into(),
        }),
        vec![],
    );
    let err = check_one(&mut failing, HarnessKind::Claude, 1, "+a\n", &mut |_| {}).unwrap_err();
    assert_eq!(err.to_string(), "Kontingent aufgebraucht");
}

#[test]
fn speicher_ersetzt_gleichen_stand_und_merkt_versand() {
    let dir = TempDir::new().unwrap();
    let store = ReviewStore::at(dir.path().join("devwerft/reviews.json"));
    assert_eq!(store.settings(), ReviewSettings::default());
    assert!(store.latest(7).is_none());

    let first = review();
    store.record(&first).unwrap();
    let mut edited = first.clone();
    edited.findings.truncate(1);
    store.record(&edited).unwrap();
    assert_eq!(store.reviews().len(), 1);
    assert_eq!(store.latest(7).unwrap().findings.len(), 1);

    store.mark_posted(7, &first.head_sha).unwrap();
    assert!(store.latest(7).unwrap().posted);

    let mut newer = first.clone();
    newer.head_sha = "fedcba".into();
    newer.reviewed_at = 5;
    store.record(&newer).unwrap();
    assert_eq!(store.latest(7).unwrap().head_sha, "fedcba");
    assert_eq!(store.reviews().len(), 2);

    let settings = ReviewSettings {
        auto: true,
        post_automatically: true,
        harness: HarnessKind::Gemini,
        second: Some(HarnessKind::Codex),
        include_own: false,
    };
    store.set_settings(settings.clone()).unwrap();
    assert_eq!(store.settings(), settings);
    assert_eq!(
        settings.reviewers(),
        [HarnessKind::Gemini, HarnessKind::Codex]
    );
    let twice = ReviewSettings {
        second: Some(HarnessKind::Gemini),
        ..settings.clone()
    };
    assert_eq!(twice.reviewers(), [HarnessKind::Gemini]);
    assert_eq!(store.reviews().len(), 2);
}

#[test]
fn speicher_liegt_im_git_verzeichnis() {
    let (_server, _author, work) = server_with_pr();
    let store = ReviewStore::open(work.path()).unwrap();
    store.record(&review()).unwrap();
    assert!(work.path().join(".git/devwerft/reviews.json").is_file());
    assert_eq!(git(work.path(), &["status", "--porcelain"]), "");
    let plain = TempDir::new().unwrap();
    assert!(ReviewStore::open(plain.path()).is_err());
}

#[test]
fn hintergrund_laesst_entwuerfe_und_wahlweise_eigene_prs_aus() {
    let mut draft = pr(2, "b");
    draft.draft = true;
    let mut own = pr(3, "c");
    own.author = "Daniel".into();
    let mut old = review();
    old.number = 1;
    let mut settings = ReviewSettings::default();
    let list = candidates(
        vec![pr(1, "a"), draft.clone(), own.clone()],
        &[old],
        &settings,
        Some("daniel"),
    );
    assert_eq!(
        list.iter().map(|c| c.watched).collect::<Vec<_>>(),
        vec![true, false, true]
    );
    assert_eq!(list[0].review.as_ref().unwrap().number, 1);
    assert!(list[1].review.is_none());

    settings.include_own = false;
    let list = candidates(vec![own], &[], &settings, Some("daniel"));
    assert!(!list[0].watched);
}

#[test]
fn kommentare_gehen_an_den_richtigen_endpunkt() {
    let cases = [
        (
            Account::new(ForgeKind::GitHub, None, "gh"),
            "o/r",
            "https://api.github.com/repos/o/r/issues/7/comments",
            "\"body\":\"Hallo\"",
        ),
        (
            Account::new(
                ForgeKind::Gitea,
                Some("https://git.example.org".into()),
                "gt",
            ),
            "o/r",
            "https://git.example.org/api/v1/repos/o/r/issues/7/comments",
            "\"body\":\"Hallo\"",
        ),
        (
            Account::new(ForgeKind::GitLab, None, "gl"),
            "gruppe/unter/r",
            "https://gitlab.com/api/v4/projects/gruppe%2Funter%2Fr/merge_requests/7/notes",
            "\"body\":\"Hallo\"",
        ),
        (
            Account::new(ForgeKind::Bitbucket, None, "bb").with_username("a@b.de"),
            "ws/r",
            "https://api.bitbucket.org/2.0/repositories/ws/r/pullrequests/7/comments",
            "\"raw\":\"Hallo\"",
        ),
        (
            Account::new(
                ForgeKind::AzureDevOps,
                Some("https://dev.azure.com/org".into()),
                "az",
            ),
            "Projekt Eins/r",
            "https://dev.azure.com/org/Projekt%20Eins/_apis/git/repositories/r/pullRequests/7/threads?api-version=7.1",
            "\"content\":\"Hallo\"",
        ),
    ];
    for (account, repo, url, body) in cases {
        let http = FakeHttp::with(vec![(201, "{}")]);
        client_for(&account, "t", &http)
            .unwrap()
            .comment_on_pull_request(repo, 7, "Hallo")
            .unwrap();
        let req = http.request(0);
        assert_eq!(req.method, Method::Post);
        assert_eq!(req.url, url);
        assert!(req.body.unwrap().contains(body), "{url}");
    }
}

#[test]
fn ungueltiger_repo_name_wird_abgelehnt() {
    let http = FakeHttp::with(vec![]);
    let gh = Account::new(ForgeKind::GitHub, None, "gh");
    assert!(
        client_for(&gh, "t", &http)
            .unwrap()
            .comment_on_pull_request("../x", 1, "a")
            .is_err()
    );
    assert!(http.requests.borrow().is_empty());
}
