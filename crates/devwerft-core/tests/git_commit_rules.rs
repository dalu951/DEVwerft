//! Commits halten sich an die Regeln des Repositorys: Hooks, Signaturpflicht,
//! Git LFS und Submodule (ADR-0045).

#[path = "common/registry.rs"]
mod registry;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::care::autopilot::{PROPOSAL_PREFIX, prepare_update_proposal};
use devwerft_core::care::{Cooldown, DirRunner, Inspector};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::flow::{FlowError, GitWorkspace, Workspace};
use devwerft_core::git::{
    CommitProblem, GitError, MergeOutcome, Operation, Repo, ReviewSide, SyncOutcome,
};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

fn write(dir: &Path, name: &str, text: &str) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn script(file: &Path, body: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, format!("#!/bin/sh\n{body}\n")).unwrap();
    executable(file, true);
}

/// Windows kennt dieses Recht nicht, dort zählt jede Datei.
fn executable(file: &Path, on: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if on { 0o755 } else { 0o644 };
        fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = (file, on);
}

/// Ein Pfad, wie ihn die Shell von Git auch unter Windows versteht.
fn sh(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

fn hook(dir: &Path, name: &str, body: &str) {
    script(&dir.join(".git/hooks").join(name), body);
}

fn init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Test Person"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "commit.gpgSign", "false"]);
    write(dir, "README.md", "Hallo\n");
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "erster"]);
}

/// Ein Projekt `work` in einem eigenen Ordner, in dem auch anderes Platz hat.
fn project() -> (TempDir, PathBuf, Repo) {
    let tmp = TempDir::new().unwrap();
    let work = tmp.path().join("work");
    init(&work);
    let repo = Repo::open(&work).unwrap();
    (tmp, work, repo)
}

fn commit_file(repo: &Repo, work: &Path, name: &str, text: &str) -> Result<String, GitError> {
    write(work, name, text);
    repo.stage(&[name])?;
    repo.commit(&format!("feat: {name}"))
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

/// Statt GnuPG: „unterschreibt“ alles, oder scheitert.
fn signing(tmp: &Path, work: &Path, works: bool) {
    let program = tmp.join("gpg");
    script(
        &program,
        if works {
            "cat >/dev/null\nprintf '\\n[GNUPG:] SIG_CREATED D 1 8 00 0 X\\n' >&2\n\
             printf -- '-----BEGIN PGP SIGNATURE-----\\n\\nabc\\n-----END PGP SIGNATURE-----\\n'"
        } else {
            "echo 'gpg: signing failed: No secret key' >&2\nexit 2"
        },
    );
    git(work, &["config", "gpg.format", "openpgp"]);
    git(work, &["config", "gpg.program", &sh(&program)]);
    git(work, &["config", "commit.gpgSign", "true"]);
}

fn is_signed(dir: &Path, rev: &str) -> bool {
    git(dir, &["cat-file", "commit", rev]).contains("gpgsig -----BEGIN PGP SIGNATURE")
}

fn has_lfs() -> bool {
    let found = Command::new("git").args(["lfs", "version"]).output();
    let found = found.is_ok_and(|o| o.status.success());
    assert!(
        found || std::env::var_os("CI").is_none(),
        "In der CI muss Git LFS vorhanden sein"
    );
    found
}

fn lfs(work: &Path) {
    write(
        work,
        ".gitattributes",
        "*.bin filter=lfs diff=lfs merge=lfs -text\n",
    );
    git(work, &["add", "."]);
    git(work, &["commit", "-qm", "lfs"]);
}

fn is_pointer(dir: &Path, spec: &str) -> bool {
    git(dir, &["cat-file", "blob", spec]).starts_with("version https://git-lfs")
}

/// Manche Rechner laden LFS-Inhalte absichtlich nicht mit.
fn lfs_with_content(work: &Path) {
    git(work, &["lfs", "install", "--local", "--skip-repo"]);
    lfs(work);
}

/// Bindet ein zweites Repository als Submodul `lib` ein.
fn submodule(tmp: &Path, work: &Path) -> PathBuf {
    let source = tmp.join("lib-source");
    init(&source);
    git(
        work,
        &["submodule", "add", "-q", source.to_str().unwrap(), "lib"],
    );
    git(work, &["commit", "-qm", "submodul"]);
    let lib = work.join("lib");
    git(&lib, &["config", "user.name", "Test Person"]);
    git(&lib, &["config", "user.email", "test@example.com"]);
    lib
}

// --- Die vier Grundfälle ---

#[test]
fn hook_darf_den_commit_ablehnen() {
    let (_tmp, work, repo) = project();
    hook(&work, "pre-commit", "echo 'Bitte erst formatieren'; exit 1");
    let before = head(&work);
    let err = commit_file(&repo, &work, "a.txt", "a\n").unwrap_err();
    assert!(err.to_string().contains("pre-commit"), "{err}");
    assert!(err.to_string().contains("Bitte erst formatieren"), "{err}");
    assert_eq!(head(&work), before);
}

#[test]
fn signaturpflicht_ergibt_signierte_commits() {
    let (tmp, work, repo) = project();
    signing(tmp.path(), &work, true);
    let id = commit_file(&repo, &work, "a.txt", "a\n").unwrap();
    assert!(is_signed(&work, &id));
}

#[test]
fn lfs_datei_liegt_als_zeiger_im_commit() {
    if !has_lfs() {
        return;
    }
    let (_tmp, work, repo) = project();
    lfs(&work);
    commit_file(&repo, &work, "bild.bin", "viele Daten\n").unwrap();
    assert!(is_pointer(&work, "HEAD:bild.bin"));
    // Im Ordner liegt weiter der Inhalt, und nichts gilt als geändert.
    assert_eq!(
        fs::read_to_string(work.join("bild.bin")).unwrap(),
        "viele Daten\n"
    );
    eprintln!("DIAG {:?}", repo.status());
    for args in [
        &["diff", "--name-only", "-z", "--", "bild.bin"][..],
        &["diff", "--", "bild.bin"],
        &["status", "--porcelain=v2"],
        &["check-attr", "-a", "bild.bin"],
        &["ls-files", "--debug", "bild.bin"],
        &["config", "--show-origin", "--get-regexp", "filter|core|diff"],
    ] {
        let out = Command::new("git").current_dir(&work).args(args).output();
        eprintln!("DIAG {args:?} {out:?}");
    }
    let raw = git2::Repository::open(&work).unwrap();
    eprintln!(
        "DIAG {:?}",
        raw.get_attr(
            Path::new("bild.bin"),
            "filter",
            git2::AttrCheckFlags::FILE_THEN_INDEX
        )
    );
    assert_eq!(repo.status().unwrap(), []);
}

#[test]
fn ungesichertes_im_submodul_geht_nicht_still_verloren() {
    let (tmp, work, repo) = project();
    let lib = submodule(tmp.path(), &work);
    write(&lib, "README.md", "geändert\n");
    let err = repo.stage(&["lib"]).unwrap_err();
    assert!(
        matches!(err, GitError::DirtySubmodule(ref p) if p == "lib"),
        "{err}"
    );

    // Ist im Submodul committet, wandert der neue Stand in den Commit.
    git(&lib, &["commit", "-qam", "neu"]);
    repo.stage(&["lib"]).unwrap();
    repo.commit("feat: lib").unwrap();
    assert_eq!(git(&work, &["rev-parse", "HEAD:lib"]), head(&lib));
}

// --- Hooks ---

#[test]
fn hooks_pruefen_und_aendern_die_nachricht() {
    let (tmp, work, repo) = project();
    let log = sh(&tmp.path().join("log"));
    hook(
        &work,
        "prepare-commit-msg",
        &format!("echo \"prepare $2\" >> {log}"),
    );
    hook(&work, "commit-msg", "echo 'Ticket: 7' >> \"$1\"");
    hook(&work, "post-commit", &format!("echo post >> {log}; exit 1"));
    commit_file(&repo, &work, "a.txt", "a\n").unwrap();
    assert_eq!(
        git(&work, &["log", "-1", "--format=%B"]).trim(),
        "feat: a.txt\nTicket: 7"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("log")).unwrap(),
        "prepare message\npost\n"
    );
}

#[test]
fn hook_darf_dateien_nachbessern_und_bereitstellen() {
    let (_tmp, work, repo) = project();
    hook(&work, "pre-commit", "echo schoen > a.txt; git add a.txt");
    commit_file(&repo, &work, "a.txt", "haesslich\n").unwrap();
    assert_eq!(git(&work, &["show", "HEAD:a.txt"]), "schoen");
    assert_eq!(repo.status().unwrap(), []);
}

#[test]
fn hooks_aus_dem_projektordner_zaehlen_auch_ohne_shebang() {
    let (_tmp, work, repo) = project();
    git(&work, &["config", "core.hooksPath", ".husky"]);
    let file = work.join(".husky/pre-commit");
    script(&file, "");
    fs::write(&file, "echo husky; exit 1\n").unwrap();
    let err = commit_file(&repo, &work, "a.txt", "a\n").unwrap_err();
    assert!(err.to_string().contains("husky"), "{err}");
    // Nicht ausführbar heißt wie bei Git: abgeschaltet.
    if cfg!(unix) {
        executable(&file, false);
        repo.commit("feat: a").unwrap();
    }
}

#[cfg(unix)]
#[test]
fn nachricht_folgt_keinem_untergeschobenen_verweis() {
    let (tmp, work, repo) = project();
    let precious = tmp.path().join("wichtig");
    fs::write(&precious, "geheim\n").unwrap();
    let message = work.join(".git/COMMIT_EDITMSG");
    let _ = fs::remove_file(&message);
    std::os::unix::fs::symlink(&precious, &message).unwrap();
    commit_file(&repo, &work, "a.txt", "a\n").unwrap();
    assert_eq!(fs::read_to_string(&precious).unwrap(), "geheim\n");

    hook(
        &work,
        "commit-msg",
        &format!("rm \"$1\"; ln -s {} \"$1\"", sh(&precious)),
    );
    assert!(commit_file(&repo, &work, "b.txt", "b\n").is_err());
    assert!(!git(&work, &["log", "--format=%B"]).contains("geheim"));
}

#[test]
fn nachbessern_laeuft_durch_hooks_und_behaelt_den_autor() {
    let (tmp, work, repo) = project();
    write(&work, "a.txt", "a\n");
    git(&work, &["add", "."]);
    git(
        &work,
        &["commit", "-qm", "a", "--author=Andere <andere@example.com>"],
    );
    signing(tmp.path(), &work, true);
    let id = repo.commit_amend("besser").unwrap();
    assert!(is_signed(&work, &id));
    assert_eq!(
        git(&work, &["log", "-1", "--format=%an %s"]),
        "Andere besser"
    );
    hook(&work, "pre-commit", "exit 1");
    assert!(matches!(
        repo.commit_amend("nein"),
        Err(GitError::Hook { .. })
    ));
}

#[test]
fn merge_haelt_sich_an_hooks_und_signatur() {
    let (tmp, work, repo) = project();
    git(&work, &["switch", "-qc", "neu"]);
    commit_file(&repo, &work, "neu.txt", "neu\n").unwrap();
    git(&work, &["switch", "-q", "main"]);
    commit_file(&repo, &work, "main.txt", "main\n").unwrap();
    hook(&work, "pre-merge-commit", "echo stopp; exit 1");
    let err = repo.merge("neu").unwrap_err();
    assert!(err.to_string().contains("stopp"), "{err}");
    assert_eq!(repo.sync_state().unwrap().operation, Operation::Merge);

    hook(&work, "pre-merge-commit", "exit 0");
    signing(tmp.path(), &work, true);
    let outcome = repo.continue_operation().unwrap();
    assert!(matches!(outcome, SyncOutcome::Done { .. }), "{outcome:?}");
    assert!(is_signed(&work, "HEAD"));
    assert_eq!(
        git(&work, &["rev-list", "--count", "--merges", "HEAD"]),
        "1"
    );
}

#[test]
fn push_fragt_pre_push_und_startet_keinen_hook_selbst() {
    let (tmp, work, repo) = project();
    let server = tmp.path().join("server.git");
    git(tmp.path(), &["init", "-q", "--bare", "server.git"]);
    git(
        &work,
        &["remote", "add", "origin", server.to_str().unwrap()],
    );
    hook(&work, "pre-push", "echo \"$1 $(cat)\"; exit 1");
    let err = repo.push(None).unwrap_err().to_string();
    let line = format!(
        "origin refs/heads/main {} refs/heads/main 0000",
        head(&work)
    );
    assert!(err.contains(&line), "{err}");

    let count = tmp.path().join("count");
    hook(&work, "pre-push", &format!("echo x >> {}", sh(&count)));
    repo.push(None).unwrap();
    assert_eq!(fs::read_to_string(&count).unwrap(), "x\n");
    assert_eq!(git(&server, &["rev-parse", "main"]), head(&work));
}

// --- Signatur ---

#[test]
fn ohne_schluessel_gibt_es_keinen_unsignierten_commit() {
    let (tmp, work, repo) = project();
    signing(tmp.path(), &work, false);
    let before = head(&work);
    let err = commit_file(&repo, &work, "a.txt", "a\n").unwrap_err();
    assert!(matches!(err, GitError::Signing(_)), "{err}");
    assert!(err.to_string().contains("No secret key"), "{err}");
    assert_eq!(head(&work), before);
}

#[test]
fn auch_release_tags_werden_signiert() {
    let (tmp, work, repo) = project();
    signing(tmp.path(), &work, true);
    git(&work, &["config", "tag.gpgSign", "true"]);
    repo.create_tag("v1", "v1\n\n## Neu\n- a").unwrap();
    let tag = git(&work, &["cat-file", "tag", "v1"]);
    assert!(
        tag.contains("## Neu") && tag.contains("PGP SIGNATURE"),
        "{tag}"
    );
    assert!(repo.create_tag("v1", "nochmal").is_err());
}

// --- Git LFS ---

#[test]
fn lfs_ueberlebt_branchwechsel_pruefen_und_verwerfen() {
    if !has_lfs() {
        return;
    }
    let (_tmp, work, repo) = project();
    lfs_with_content(&work);
    commit_file(&repo, &work, "bild.bin", "eins\n").unwrap();
    repo.create_branch("neu", true).unwrap();
    commit_file(&repo, &work, "bild.bin", "zwei\n").unwrap();
    let read = || fs::read_to_string(work.join("bild.bin")).unwrap();
    repo.switch_branch("main").unwrap();
    assert_eq!(read(), "eins\n");

    // Neu geschrieben, aber gleich: weder Status noch „Prüfen“ zeigen etwas.
    write(&work, "bild.bin", "eins\n");
    let file = fs::File::options()
        .write(true)
        .open(work.join("bild.bin"))
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    drop(file);
    assert_eq!(repo.status().unwrap(), []);
    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());

    write(&work, "bild.bin", "drei\n");
    let files = repo.review(ReviewSide::Open).unwrap();
    assert!(files[0].whole_file && files[0].hunks.len() == 1);
    let hunk = files[0].hunks[0].id.clone();
    repo.reject_hunk("bild.bin", &hunk).unwrap();
    assert_eq!(read(), "eins\n");
    write(&work, "bild.bin", "drei\n");
    repo.accept_hunk("bild.bin", &hunk).unwrap();
    assert!(is_pointer(&work, ":bild.bin"));
    repo.commit("feat: drei").unwrap();
    write(&work, "bild.bin", "vier\n");
    repo.discard_file("bild.bin").unwrap();
    assert_eq!(read(), "drei\n");
}

#[test]
fn push_uebertraegt_auch_den_inhalt_der_lfs_dateien() {
    if !has_lfs() {
        return;
    }
    let (tmp, work, repo) = project();
    lfs(&work);
    commit_file(&repo, &work, "bild.bin", "viele Daten\n").unwrap();
    git(tmp.path(), &["init", "-q", "--bare", "server.git"]);
    let server = sh(&tmp.path().join("server.git"));
    let url = format!("file:///{}", server.trim_start_matches('/'));
    git(&work, &["remote", "add", "origin", &url]);
    repo.push(None).unwrap();
    git(tmp.path(), &["clone", "-q", "-b", "main", &url, "klon"]);
    let klon = tmp.path().join("klon");
    git(&klon, &["lfs", "install", "--local"]);
    git(&klon, &["lfs", "pull"]);
    assert_eq!(
        fs::read_to_string(klon.join("bild.bin")).unwrap(),
        "viele Daten\n"
    );
}

// --- Submodule ---

#[test]
fn fremdes_repository_wird_nicht_zum_leeren_ordner() {
    let (_tmp, work, repo) = project();
    init(&work.join("tief"));
    let change = repo.status().unwrap().remove(0);
    let err = repo.stage(&[&change.path]).unwrap_err();
    assert!(matches!(err, GitError::NestedRepository(_)), "{err}");
}

#[test]
fn submodul_muss_vor_dem_projekt_gepusht_sein() {
    let (tmp, work, repo) = project();
    let lib = submodule(tmp.path(), &work);
    let server = tmp.path().join("server.git");
    git(tmp.path(), &["init", "-q", "--bare", "server.git"]);
    git(
        &work,
        &["remote", "add", "origin", server.to_str().unwrap()],
    );
    repo.push(None).unwrap();

    write(&lib, "neu.txt", "neu\n");
    git(&lib, &["add", "."]);
    git(&lib, &["commit", "-qm", "neu"]);
    repo.stage(&["lib"]).unwrap();
    repo.commit("feat: lib").unwrap();
    let err = repo.push(None).unwrap_err();
    assert!(matches!(err, GitError::UnpushedSubmodule(_)), "{err}");
    git(&lib, &["push", "-q", "origin", "HEAD:refs/heads/neu"]);
    repo.push(None).unwrap();
}

#[test]
fn arbeitskopie_laesst_submodule_unberuehrt() {
    let (tmp, work, repo) = project();
    submodule(tmp.path(), &work);
    let wt = repo
        .add_worktree(&tmp.path().join("wts"), "Neu", "claude")
        .unwrap();
    assert!(wt.changes.is_empty(), "{:?}", wt.changes);
    write(&wt.path, "neu.txt", "neu\n");
    repo.commit_worktree(&wt.name, "feat: neu")
        .unwrap()
        .unwrap();
    repo.merge_worktree(&wt.name).unwrap();
    repo.remove_worktree(&wt.name, true).unwrap();
    assert!(git(&work, &["ls-tree", "HEAD", "lib"]).starts_with("160000"));
    assert!(work.join("lib/README.md").is_file());
    assert_eq!(repo.status().unwrap(), []);
}

// --- Dieselben Regeln auf allen Wegen ---

#[test]
fn parallele_agenten_uebernehmen_nach_den_regeln() {
    let (tmp, work, repo) = project();
    let wts = tmp.path().join("wts");
    let wt = repo.add_worktree(&wts, "Neu", "claude").unwrap();
    write(&wt.path, "neu.txt", "neu\n");
    signing(tmp.path(), &work, true);
    let id = repo
        .commit_worktree(&wt.name, "feat: neu")
        .unwrap()
        .unwrap();
    assert!(is_signed(&work, &id));

    commit_file(&repo, &work, "main.txt", "main\n").unwrap();
    let before = head(&work);
    hook(&work, "pre-merge-commit", "exit 1");
    assert!(matches!(
        repo.merge_worktree(&wt.name),
        Err(GitError::Hook { .. })
    ));
    assert_eq!(head(&work), before);
    assert_eq!(repo.status().unwrap(), []);
    fs::remove_file(work.join(".git/hooks/pre-merge-commit")).unwrap();
    let outcome = repo.merge_worktree(&wt.name).unwrap();
    assert!(matches!(
        outcome,
        MergeOutcome::Merged {
            fast_forward: false,
            ..
        }
    ));
    assert!(is_signed(&work, "HEAD"));
}

#[test]
fn gefuehrter_ablauf_haelt_sich_an_die_regeln() {
    let (tmp, work, repo) = project();
    if has_lfs() {
        lfs(&work);
    }
    signing(tmp.path(), &work, true);
    hook(
        &work,
        "pre-commit",
        "test ! -e verboten || { echo verboten; exit 1; }",
    );
    let mut flow = GitWorkspace::open(&work).unwrap();
    flow.start_branch("devwerft/x").unwrap();
    write(&work, "bild.bin", "viele Daten\n");
    write(&work, "verboten", "x\n");
    let err = flow.commit_all("feat: x").unwrap_err();
    assert!(matches!(err, FlowError::Hook { .. }), "{err}");
    fs::remove_file(work.join("verboten")).unwrap();
    let id = flow.commit_all("feat: x").unwrap();
    assert!(is_signed(&work, &id));
    if has_lfs() {
        assert!(is_pointer(&work, "HEAD:bild.bin"));
    }
    assert!(flow.changed_files().unwrap().is_empty());

    let lib = submodule(tmp.path(), &work);
    write(&lib, "README.md", "geändert\n");
    let err = flow.commit_all("feat: y").unwrap_err();
    assert!(err.to_string().contains("Submodul lib"), "{err}");
    drop(repo);
}

/// `cargo update`, das nur eine neue Sperrdatei schreibt.
struct FakeCargo;
impl DirRunner for FakeCargo {
    fn run_in(&self, dir: &Path, _: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
        fs::write(dir.join("Cargo.lock"), "version = 4\n# neu\n").unwrap();
        fs::write(dir.join("daten.bin"), "viele Daten\n").unwrap();
        Ok(CommandOutput {
            success: true,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}

#[test]
fn autopilot_haelt_sich_an_die_regeln() {
    let (tmp, work, _repo) = project();
    if has_lfs() {
        lfs(&work);
    }
    write(&work, "Cargo.toml", "[package]\nname = \"x\"\n");
    write(&work, "Cargo.lock", "version = 4\n");
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "cargo"]);
    let branch = format!("{PROPOSAL_PREFIX}1");
    let verzeichnis = registry::Registry::default();
    let run = || {
        prepare_update_proposal(
            &work,
            "main",
            &branch,
            &tmp.path().join("wt"),
            &FakeCargo,
            &Inspector::new(&verzeichnis, Cooldown::default(), registry::now()),
        )
    };

    hook(&work, "pre-commit", "echo 'nicht so'; exit 1");
    let err = run().unwrap_err();
    assert!(err.to_string().contains("nicht so"), "{err}");
    assert_eq!(git(&work, &["branch", "--list", &branch]), "");

    // Im Autopiloten darf auch kein anderer Hook ungeschützt laufen.
    let ran = tmp.path().join("ran");
    hook(&work, "post-checkout", &format!("touch {}", sh(&ran)));
    hook(&work, "pre-commit", "exit 0");
    signing(tmp.path(), &work, true);
    let out = run().unwrap();
    assert!(is_signed(&work, &out.commit));
    if has_lfs() {
        assert!(is_pointer(&work, &format!("{branch}:daten.bin")));
    }
    assert!(!ran.exists());
}

// --- Vorher zeigen ---

#[test]
fn regeln_stehen_vor_dem_commit_fest() {
    let (tmp, work, repo) = project();
    assert_eq!(repo.commit_rules().unwrap(), Default::default());
    signing(tmp.path(), &work, true);
    hook(&work, "pre-commit", "exit 0");
    let lib = submodule(tmp.path(), &work);
    write(&lib, "README.md", "geändert\n");
    init(&work.join("tief"));
    let rules = repo.commit_rules().unwrap();
    assert_eq!(rules.hooks, ["pre-commit"]);
    assert!(rules.signed);
    assert_eq!(rules.problems.len(), 2, "{:?}", rules.problems);
    assert!(
        rules
            .problems
            .contains(&CommitProblem::DirtySubmodule { path: "lib".into() })
    );
}

#[test]
fn nur_ausgewaehlte_dateien_laufen_durch_die_regeln() {
    let (tmp, work, repo) = project();
    signing(tmp.path(), &work, true);
    write(&work, "anderes.txt", "x\n");
    repo.stage(&["anderes.txt"]).unwrap();
    write(&work, "design.css", "a{}\n");
    let id = repo
        .commit_only(&["design.css"], "style: x")
        .unwrap()
        .unwrap();
    assert!(is_signed(&work, &id));
    assert_eq!(
        git(&work, &["show", "--name-only", "--format=", "HEAD"]),
        "design.css"
    );
    assert_eq!(
        git(&work, &["diff", "--cached", "--name-only"]),
        "anderes.txt"
    );
    hook(
        &work,
        "pre-commit",
        "test \"$(git diff --cached --name-only)\" != design.css",
    );
    write(&work, "design.css", "b{}\n");
    assert!(repo.commit_only(&["design.css"], "style: y").is_err());
}

/// Setzt den Schalter, sobald `ready` gilt, und misst, wie lange `work` danach
/// noch braucht.
fn cancel_when<T: Send>(
    cancel: &AtomicBool,
    ready: impl Fn() -> bool + Sync,
    work: impl FnOnce() -> T + Send,
) -> (T, Duration) {
    std::thread::scope(|s| {
        let run = s.spawn(work);
        let since = Instant::now();
        while !ready() {
            assert!(since.elapsed() < Duration::from_secs(30), "startet nicht");
            std::thread::sleep(Duration::from_millis(10));
        }
        cancel.store(true, Ordering::Relaxed);
        let since = Instant::now();
        (run.join().unwrap(), since.elapsed())
    })
}

#[test]
fn anhalten_bricht_einen_laufenden_hook_ab() {
    let (_tmp, work, repo) = project();
    hook(&work, "pre-commit", "touch laeuft; sleep 60");
    let before = head(&work);
    let cancel = Arc::new(AtomicBool::new(false));
    let repo = repo.stoppable(&cancel);
    write(&work, "a.txt", "a");
    repo.stage(&["a.txt"]).unwrap();
    let (result, took) = cancel_when(
        &cancel,
        || work.join("laeuft").exists(),
        move || repo.commit("feat: a"),
    );
    assert!(
        matches!(&result, Err(GitError::Hook { reason, .. }) if reason == "angehalten"),
        "{result:?}"
    );
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(head(&work), before);

    // Danach geht es normal weiter, nichts ist gesperrt.
    hook(&work, "pre-commit", "exit 0");
    Repo::open(&work).unwrap().commit("feat: a").unwrap();
    assert_ne!(head(&work), before);
}

#[test]
fn anhalten_bricht_eine_haengende_uebertragung_ab() {
    let (_tmp, work, repo) = project();
    // Nimmt Verbindungen an und antwortet nie.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.git", server.local_addr().unwrap());
    git(&work, &["config", "http.proxy", ""]);
    git(&work, &["remote", "add", "origin", &url]);
    server.set_nonblocking(true).unwrap();
    let held = std::sync::Mutex::new(Vec::new());
    let cancel = Arc::new(AtomicBool::new(false));
    let repo = repo.stoppable(&cancel);
    let (result, took) = cancel_when(
        &cancel,
        || {
            let mut held = held.lock().unwrap();
            held.extend(server.accept().ok());
            !held.is_empty()
        },
        move || {
            repo.push_refs(
                "origin",
                &["refs/heads/main:refs/heads/main".into()],
                false,
                None,
            )
        },
    );
    assert!(result.is_err());
    assert!(took < Duration::from_secs(8), "{took:?}");
}
