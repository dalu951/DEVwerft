//! Verhaltenstests für Holen, Pull, Push, Remotes sowie Merge und Rebase mit
//! Konflikten. Jeder Test baut sich ein Bare-Repository als „Server“ und zwei
//! Klone als Rechner von zwei Personen.

use std::fs;
use std::path::Path;
use std::process::Command;

use devwerft_core::git::{Operation, PullMode, Repo, Segment, SyncOutcome};
use tempfile::TempDir;

#[path = "common/lines.rs"]
mod lines;
use lines::text;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn identitaet(dir: &Path) {
    git(dir, &["config", "user.name", "Test Person"]);
    git(dir, &["config", "user.email", "test@example.com"]);
}

/// Server (bare) plus zwei Klone `a` und `b` mit gemeinsamem ersten Commit auf `main`.
struct Aufbau {
    _tmp: TempDir,
    server: std::path::PathBuf,
    a: std::path::PathBuf,
    b: std::path::PathBuf,
}

fn aufbau() -> Aufbau {
    let tmp = TempDir::new().unwrap();
    let server = tmp.path().join("server.git");
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    fs::create_dir(&server).unwrap();
    git(&server, &["init", "--bare", "-b", "main"]);
    fs::create_dir(&a).unwrap();
    git(&a, &["init", "-b", "main"]);
    identitaet(&a);
    fs::write(a.join("text.txt"), "eins\nzwei\ndrei\n").unwrap();
    git(&a, &["add", "."]);
    git(&a, &["commit", "-m", "erster"]);
    git(&a, &["remote", "add", "origin", server.to_str().unwrap()]);
    git(&a, &["push", "-u", "origin", "main"]);
    git(
        tmp.path(),
        &["clone", server.to_str().unwrap(), b.to_str().unwrap()],
    );
    identitaet(&b);
    Aufbau {
        _tmp: tmp,
        server,
        a,
        b,
    }
}

fn commit(dir: &Path, datei: &str, inhalt: &str, nachricht: &str) {
    fs::write(dir.join(datei), inhalt).unwrap();
    git(dir, &["add", datei]);
    git(dir, &["commit", "-m", nachricht]);
}

#[test]
fn holen_zeigt_vor_und_hinter() {
    let s = aufbau();
    commit(&s.b, "neu.txt", "x\n", "von b");
    git(&s.b, &["push"]);
    commit(&s.a, "lokal.txt", "y\n", "von a");

    let repo = Repo::open(&s.a).unwrap();
    let vorher = repo.sync_state().unwrap();
    assert_eq!((vorher.ahead, vorher.behind), (1, 0));
    assert_eq!(vorher.upstream.as_deref(), Some("origin/main"));
    assert_eq!(vorher.remote.as_deref(), Some("origin"));

    repo.fetch("origin", None).unwrap();
    let nachher = repo.sync_state().unwrap();
    assert_eq!((nachher.ahead, nachher.behind), (1, 1));
    assert!(nachher.last_fetch.is_some());
    assert_eq!(nachher.operation, Operation::None);
}

#[test]
fn pull_mit_rebase_ohne_konflikt_und_push() {
    let s = aufbau();
    commit(&s.b, "neu.txt", "x\n", "von b");
    git(&s.b, &["push"]);
    commit(&s.a, "lokal.txt", "y\n", "von a");

    let repo = Repo::open(&s.a).unwrap();
    let ergebnis = repo.pull(PullMode::Rebase, None).unwrap();
    assert!(matches!(ergebnis, SyncOutcome::Done { .. }));
    let stand = repo.sync_state().unwrap();
    assert_eq!((stand.ahead, stand.behind), (1, 0));

    assert_eq!(repo.push(None).unwrap(), "origin/main");
    assert_eq!(repo.sync_state().unwrap().ahead, 0);
    // Nichts mehr zu holen.
    assert_eq!(
        repo.pull(PullMode::Merge, None).unwrap(),
        SyncOutcome::UpToDate
    );
}

#[test]
fn push_wird_abgelehnt_wenn_server_weiter_ist() {
    let s = aufbau();
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "von b");
    git(&s.b, &["push"]);
    commit(&s.a, "lokal.txt", "y\n", "von a");

    let fehler = Repo::open(&s.a).unwrap().push(None).unwrap_err();
    assert!(fehler.to_string().contains("neuere Commits"), "{fehler}");
}

#[test]
fn erster_push_legt_upstream_an() {
    let s = aufbau();
    git(&s.a, &["switch", "-c", "feature"]);
    commit(&s.a, "f.txt", "f\n", "feature");
    let repo = Repo::open(&s.a).unwrap();
    assert!(repo.sync_state().unwrap().upstream.is_none());

    assert_eq!(repo.push(None).unwrap(), "origin/feature");
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.upstream.as_deref(), Some("origin/feature"));
    assert_eq!(stand.ahead, 0);
    let _ = &s.server;
}

#[test]
fn pull_ohne_upstream_erklaert_sich() {
    let s = aufbau();
    git(&s.a, &["switch", "-c", "nur-lokal"]);
    let fehler = Repo::open(&s.a)
        .unwrap()
        .pull(PullMode::Merge, None)
        .unwrap_err();
    assert!(fehler.to_string().contains("Pushe ihn zuerst"), "{fehler}");
}

#[test]
fn merge_konflikt_loesen_und_abschliessen() {
    let s = aufbau();
    git(&s.a, &["config", "core.autocrlf", "false"]);
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "b ändert zwei");
    git(&s.b, &["push"]);
    commit(&s.a, "text.txt", "eins\nA\ndrei\n", "a ändert zwei");

    let repo = Repo::open(&s.a).unwrap();
    let ergebnis = repo.pull(PullMode::Merge, None).unwrap();
    assert_eq!(
        ergebnis,
        SyncOutcome::Conflicts {
            files: vec!["text.txt".into()]
        }
    );
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.operation, Operation::Merge);
    assert_eq!(stand.conflicts, vec!["text.txt".to_string()]);
    assert_eq!(stand.incoming.as_deref(), Some("origin/main"));

    let datei = repo.conflict_file("text.txt").unwrap();
    assert!(!datei.binary);
    assert_eq!(datei.ours.as_deref(), Some("eins\nA\ndrei\n"));
    assert_eq!(datei.theirs.as_deref(), Some("eins\nB\ndrei\n"));
    assert_eq!(datei.base.as_deref(), Some("eins\nzwei\ndrei\n"));
    assert_eq!(
        datei.segments[1],
        Segment::Conflict {
            ours: "A\n".into(),
            base: Some("zwei\n".into()),
            theirs: "B\n".into()
        }
    );

    // Abschließen geht erst, wenn alles gelöst ist.
    assert!(matches!(
        repo.continue_operation().unwrap(),
        SyncOutcome::Conflicts { .. }
    ));
    repo.resolve_conflict("text.txt", Some("eins\nA und B\ndrei\n"))
        .unwrap();
    assert!(repo.sync_state().unwrap().conflicts.is_empty());
    assert!(matches!(
        repo.continue_operation().unwrap(),
        SyncOutcome::Done { .. }
    ));
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.operation, Operation::None);
    assert_eq!((stand.ahead, stand.behind), (2, 0));
    assert_eq!(text(s.a.join("text.txt")), "eins\nA und B\ndrei\n");
}

/// So richtet Git für Windows sich üblicherweise ein.
#[test]
fn konflikt_mit_windows_zeilenenden_loesen() {
    let s = aufbau();
    git(&s.a, &["config", "core.autocrlf", "true"]);
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "b ändert zwei");
    git(&s.b, &["push"]);
    commit(&s.a, "text.txt", "eins\r\nA\r\ndrei\r\n", "a ändert zwei");

    let repo = Repo::open(&s.a).unwrap();
    repo.pull(PullMode::Merge, None).unwrap();
    let datei = repo.conflict_file("text.txt").unwrap();
    assert_eq!(datei.segments.len(), 3, "{:?}", datei.segments);
    assert!(
        matches!(&datei.segments[1], Segment::Conflict { ours, .. } if ours == "A\r\n"),
        "{:?}",
        datei.segments
    );
    repo.resolve_conflict("text.txt", Some("eins\r\nA und B\r\ndrei\r\n"))
        .unwrap();
    repo.continue_operation().unwrap();
    assert!(repo.status().unwrap().is_empty());
    let raw = Command::new("git")
        .current_dir(&s.a)
        .args(["cat-file", "blob", "HEAD:text.txt"])
        .output()
        .unwrap();
    assert_eq!(raw.stdout, b"eins\nA und B\ndrei\n");
}

#[test]
fn rebase_konflikt_mit_ganzer_fassung_loesen() {
    let s = aufbau();
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "b ändert zwei");
    git(&s.b, &["push"]);
    commit(&s.a, "text.txt", "eins\nA\ndrei\n", "a ändert zwei");
    commit(&s.a, "andere.txt", "x\n", "a zweiter");

    let repo = Repo::open(&s.a).unwrap();
    let ergebnis = repo.pull(PullMode::Rebase, None).unwrap();
    assert!(matches!(ergebnis, SyncOutcome::Conflicts { .. }));
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.operation, Operation::Rebase);
    assert_eq!(stand.branch.as_deref(), Some("main"));
    assert_eq!(stand.upstream.as_deref(), Some("origin/main"));
    assert_eq!(stand.step, Some((1, 2)));
    assert_eq!(stand.incoming.as_deref(), Some("a ändert zwei"));

    // Beim Rebase ist „theirs“ der eigene Commit, der neu aufgesetzt wird.
    repo.resolve_with_side("text.txt", true).unwrap();
    let ergebnis = repo.continue_operation().unwrap();
    assert!(matches!(ergebnis, SyncOutcome::Done { .. }), "{ergebnis:?}");
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.operation, Operation::None);
    assert_eq!((stand.ahead, stand.behind), (2, 0));
}

#[test]
fn rebase_ueberspringt_leer_gewordenen_commit() {
    let s = aufbau();
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "b ändert zwei");
    git(&s.b, &["push"]);
    commit(&s.a, "text.txt", "eins\nA\ndrei\n", "a ändert zwei");

    let repo = Repo::open(&s.a).unwrap();
    repo.pull(PullMode::Rebase, None).unwrap();
    // Server-Fassung wählen: der eigene Commit bleibt leer zurück.
    repo.resolve_with_side("text.txt", false).unwrap();
    let ergebnis = repo.continue_operation().unwrap();
    assert!(!matches!(ergebnis, SyncOutcome::Conflicts { .. }));
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.operation, Operation::None);
    assert_eq!((stand.ahead, stand.behind), (0, 0));
}

#[test]
fn abbrechen_stellt_alten_stand_her() {
    let s = aufbau();
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "b");
    git(&s.b, &["push"]);
    commit(&s.a, "text.txt", "eins\nA\ndrei\n", "a");

    let repo = Repo::open(&s.a).unwrap();
    repo.pull(PullMode::Merge, None).unwrap();
    // Während des Vorgangs sind weitere Pulls gesperrt.
    assert!(repo.pull(PullMode::Merge, None).is_err());
    repo.abort_operation().unwrap();
    let stand = repo.sync_state().unwrap();
    assert_eq!(stand.operation, Operation::None);
    assert!(stand.conflicts.is_empty());
    assert_eq!(text(s.a.join("text.txt")), "eins\nA\ndrei\n");
}

#[test]
fn geloeschte_datei_im_konflikt() {
    let s = aufbau();
    git(&s.b, &["rm", "-q", "text.txt"]);
    git(&s.b, &["commit", "-m", "b löscht"]);
    git(&s.b, &["push"]);
    commit(&s.a, "text.txt", "eins\nA\ndrei\n", "a ändert");

    let repo = Repo::open(&s.a).unwrap();
    assert!(matches!(
        repo.pull(PullMode::Merge, None).unwrap(),
        SyncOutcome::Conflicts { .. }
    ));
    let datei = repo.conflict_file("text.txt").unwrap();
    assert!(datei.theirs.is_none());
    repo.resolve_conflict("text.txt", None).unwrap();
    assert!(matches!(
        repo.continue_operation().unwrap(),
        SyncOutcome::Done { .. }
    ));
    assert!(!s.a.join("text.txt").exists());
}

#[test]
fn merge_eines_lokalen_branches() {
    let s = aufbau();
    git(&s.a, &["switch", "-c", "feature"]);
    commit(&s.a, "f.txt", "f\n", "feature-arbeit");
    git(&s.a, &["switch", "main"]);
    let repo = Repo::open(&s.a).unwrap();
    assert!(matches!(
        repo.merge("feature").unwrap(),
        SyncOutcome::Done { .. }
    ));
    assert_eq!(repo.merge("feature").unwrap(), SyncOutcome::UpToDate);
    assert!(repo.merge("--help").is_err());
    assert!(repo.merge("gibt-es-nicht").is_err());
}

#[test]
fn merge_mit_ungesicherten_aenderungen_wird_verweigert() {
    let s = aufbau();
    commit(&s.b, "text.txt", "eins\nB\ndrei\n", "b");
    git(&s.b, &["push"]);
    fs::write(s.a.join("text.txt"), "ungesichert\n").unwrap();
    let fehler = Repo::open(&s.a)
        .unwrap()
        .pull(PullMode::Merge, None)
        .unwrap_err();
    assert!(fehler.to_string().contains("Ungesicherte"), "{fehler}");
}

#[test]
fn remotes_verwalten() {
    let s = aufbau();
    let repo = Repo::open(&s.a).unwrap();
    assert_eq!(repo.remotes().unwrap().len(), 1);

    repo.add_remote("spiegel", "https://example.com/a/b.git")
        .unwrap();
    assert!(repo.add_remote("spiegel", "https://x/y/z").is_err());
    assert!(repo.add_remote("kein name", "https://x/y/z").is_err());
    assert!(repo.add_remote("boese", "ext::sh -c x").is_err());

    repo.set_remote_url("spiegel", "git@example.com:a/c.git")
        .unwrap();
    repo.rename_remote("spiegel", "backup").unwrap();
    let liste = repo.remotes().unwrap();
    let backup = liste.iter().find(|r| r.name == "backup").unwrap();
    assert_eq!(backup.url, "git@example.com:a/c.git");

    repo.remove_remote("backup").unwrap();
    assert_eq!(repo.remotes().unwrap().len(), 1);
    assert!(repo.remove_remote("backup").is_err());
}

#[test]
fn holen_von_unbekanntem_remote_scheitert_verstaendlich() {
    let s = aufbau();
    let fehler = Repo::open(&s.a)
        .unwrap()
        .fetch("nirgends", None)
        .unwrap_err();
    assert!(fehler.to_string().contains("nirgends"));
}

#[test]
#[cfg(unix)]
fn fetch_unattended_ignoriert_lokales_ssh_command() {
    let dir = TempDir::new().unwrap();
    let marker = dir.path().join("ssh-lief");
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let repo = Repo::open(dir.path()).unwrap();
    repo.add_remote("origin", "ssh://git@127.0.0.1:1/owner/repo.git")
        .unwrap();
    let cmd = format!("sh -c 'touch \"{}\" && exit 1'", marker.display());
    git(dir.path(), &["config", "core.sshCommand", &cmd]);

    let _ = repo.fetch_unattended("origin", None, std::time::Duration::from_secs(5));
    assert!(
        !marker.exists(),
        "lokales core.sshCommand darf bei fetch_unattended nicht ausgeführt werden"
    );
}

#[test]
#[cfg(unix)]
fn resolve_conflict_und_put_back_blocken_symlink_eltern() {
    let s = aufbau();
    let outside = TempDir::new().unwrap();
    let victim = outside.path().join("opfer.txt");
    fs::write(&victim, "sicher").unwrap();
    std::os::unix::fs::symlink(outside.path(), s.a.join("ausbruch")).unwrap();
    let repo = Repo::open(&s.a).unwrap();
    let head = repo.log(1).unwrap()[0].id.clone();

    assert!(matches!(
        repo.resolve_conflict("ausbruch/opfer.txt", Some("kaputt")),
        Err(devwerft_core::git::GitError::InvalidPath(_))
    ));
    assert!(matches!(
        repo.resolve_with_side("ausbruch/opfer.txt", false),
        Err(devwerft_core::git::GitError::InvalidPath(_))
    ));
    assert!(matches!(
        repo.put_back(&head, "ausbruch/opfer.txt"),
        Err(devwerft_core::git::GitError::InvalidPath(_))
    ));
    assert_eq!(fs::read_to_string(&victim).unwrap(), "sicher");
}
