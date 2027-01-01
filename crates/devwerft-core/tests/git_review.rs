//! Verhaltenstests für das abschnittsweise Prüfen von Änderungen (ADR-0020).
//! Jeder Test arbeitet in einem eigenen temporären Repository.

use std::fs;
use std::path::Path;

use devwerft_core::git::{
    ChangeKind, GitError, LineKind, NewReviewNote, Repo, ReviewFile, ReviewSide, feedback_prompt,
};
use tempfile::TempDir;

#[path = "common/lines.rs"]
mod lines;
use lines::text;

fn schreibe(dir: &Path, name: &str, inhalt: &str) {
    fs::write(dir.join(name), inhalt).unwrap();
}

fn lies(dir: &Path, name: &str) -> String {
    text(dir.join(name))
}

/// Zwanzig nummerierte Zeilen, damit Änderungen oben und unten getrennte Abschnitte ergeben.
fn zeilen(ersetzt: &[(usize, &str)]) -> String {
    (1..=20)
        .map(|n| {
            ersetzt
                .iter()
                .find(|(nr, _)| *nr == n)
                .map(|(_, t)| t.to_string())
                .unwrap_or_else(|| format!("zeile {n}"))
        })
        .map(|z| z + "\n")
        .collect()
}

/// Repo mit `app.txt` (zwanzig Zeilen) im ersten Commit.
fn repo_mit_datei() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    schreibe(dir.path(), "app.txt", &zeilen(&[]));
    repo.stage(&["app.txt"]).unwrap();
    repo.commit("feat: start").unwrap();
    (dir, repo)
}

/// Agent hat oben Zeile 2 und unten Zeile 19 geändert: zwei Abschnitte.
fn zwei_abschnitte() -> (TempDir, Repo) {
    let (dir, repo) = repo_mit_datei();
    schreibe(
        dir.path(),
        "app.txt",
        &zeilen(&[(2, "oben neu"), (19, "unten neu")]),
    );
    (dir, repo)
}

fn datei<'a>(files: &'a [ReviewFile], path: &str) -> &'a ReviewFile {
    files
        .iter()
        .find(|f| f.path == path)
        .expect("Datei fehlt in der Prüfliste")
}

#[test]
fn offene_aenderungen_kommen_als_einzelne_abschnitte() {
    let (_dir, repo) = zwei_abschnitte();

    let files = repo.review(ReviewSide::Open).unwrap();

    let app = datei(&files, "app.txt");
    assert_eq!(app.change, ChangeKind::Modified);
    assert!(!app.whole_file);
    assert_eq!(app.hunks.len(), 2);
    let oben = &app.hunks[0];
    assert_eq!((oben.added, oben.removed), (1, 1));
    let neu = oben
        .lines
        .iter()
        .find(|l| l.kind == LineKind::Added)
        .unwrap();
    assert_eq!(neu.text, "oben neu");
    assert_eq!(neu.new_line, Some(2));
    assert_eq!(neu.old_line, None);
    let alt = oben
        .lines
        .iter()
        .find(|l| l.kind == LineKind::Removed)
        .unwrap();
    assert_eq!(alt.text, "zeile 2");
    assert_eq!(alt.old_line, Some(2));
    assert_ne!(app.hunks[0].id, app.hunks[1].id);
}

#[test]
fn annehmen_stellt_nur_diesen_abschnitt_bereit() {
    let (dir, repo) = zwei_abschnitte();
    let oben = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt").hunks[0].clone();

    repo.accept_hunk("app.txt", &oben.id).unwrap();

    let offen = repo.review(ReviewSide::Open).unwrap();
    assert_eq!(datei(&offen, "app.txt").hunks.len(), 1);
    assert!(
        datei(&offen, "app.txt").hunks[0]
            .lines
            .iter()
            .any(|l| l.text == "unten neu")
    );
    let angenommen = repo.review(ReviewSide::Accepted).unwrap();
    assert_eq!(datei(&angenommen, "app.txt").hunks.len(), 1);
    assert_eq!(datei(&angenommen, "app.txt").hunks[0].id, oben.id);
    // Das Arbeitsverzeichnis bleibt unverändert.
    assert_eq!(
        lies(dir.path(), "app.txt"),
        zeilen(&[(2, "oben neu"), (19, "unten neu")])
    );
}

#[test]
fn abschnitt_ids_bleiben_stabil_wenn_davor_angenommen_wird() {
    let (_dir, repo) = zwei_abschnitte();
    let vorher = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt")
        .hunks
        .clone();

    repo.accept_hunk("app.txt", &vorher[0].id).unwrap();

    let nachher = repo.review(ReviewSide::Open).unwrap();
    assert_eq!(datei(&nachher, "app.txt").hunks[0].id, vorher[1].id);
    repo.accept_hunk("app.txt", &vorher[1].id).unwrap();
    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());
}

#[test]
fn ablehnen_setzt_nur_diesen_abschnitt_zurueck_und_laesst_sich_rueckgaengig_machen() {
    let (dir, repo) = zwei_abschnitte();
    let unten = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt").hunks[1].clone();

    let undo = repo.reject_hunk("app.txt", &unten.id).unwrap();

    assert_eq!(lies(dir.path(), "app.txt"), zeilen(&[(2, "oben neu")]));
    repo.undo_reject(&undo).unwrap();
    assert_eq!(
        lies(dir.path(), "app.txt"),
        zeilen(&[(2, "oben neu"), (19, "unten neu")])
    );
}

#[test]
fn ablehnen_nach_annehmen_eines_anderen_abschnitts() {
    let (dir, repo) = zwei_abschnitte();
    let hunks = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt")
        .hunks
        .clone();

    repo.accept_hunk("app.txt", &hunks[0].id).unwrap();
    repo.reject_hunk("app.txt", &hunks[1].id).unwrap();

    assert_eq!(lies(dir.path(), "app.txt"), zeilen(&[(2, "oben neu")]));
    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());
    repo.commit("feat: nur oben").unwrap();
    assert!(repo.status().unwrap().is_empty());
}

#[test]
fn abschnitte_mit_neuer_laenge_in_einem_unterordner() {
    let (dir, repo) = repo_mit_datei();
    let datei_name = "über uns/a b.txt";
    let datei_pfad = dir.path().join(datei_name);
    fs::create_dir(datei_pfad.parent().unwrap()).unwrap();
    // Lauter gleiche Zeilen: Ein falsch gezählter Abschnitt landete woanders.
    let gleich = "x\n".repeat(30);
    fs::write(&datei_pfad, &gleich).unwrap();
    repo.stage(&[datei_name]).unwrap();
    repo.commit("feat: seite").unwrap();
    let neu = |oben: &str, mitte: &str, ohne_ende: bool| {
        let ende = if ohne_ende { "ende" } else { "x\n" };
        format!(
            "x\n{oben}{}{mitte}{}{ende}",
            "x\n".repeat(12),
            "x\n".repeat(15)
        )
    };
    schreibe(dir.path(), datei_name, &neu("a\nb\nc\nx\n", "m\n", true));
    let hunks = |seite| {
        datei(&repo.review(seite).unwrap(), datei_name)
            .hunks
            .clone()
    };
    assert_eq!(hunks(ReviewSide::Open).len(), 3);

    repo.accept_hunk(datei_name, &hunks(ReviewSide::Open)[1].id)
        .unwrap();
    assert_eq!(hunks(ReviewSide::Accepted).len(), 1);
    repo.reject_hunk(datei_name, &hunks(ReviewSide::Open)[0].id)
        .unwrap();
    assert_eq!(lies(dir.path(), datei_name), neu("x\n", "m\n", true));
    // Der letzte offene Abschnitt: Danach gleicht die Datei dem Index.
    repo.reject_hunk(datei_name, &hunks(ReviewSide::Open)[0].id)
        .unwrap();
    assert_eq!(lies(dir.path(), datei_name), neu("x\n", "m\n", false));
    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());
    assert_eq!(hunks(ReviewSide::Accepted).len(), 1);
}

#[cfg(unix)]
#[test]
fn ausfuehrbares_bleibt_ausfuehrbar() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, repo) = repo_mit_datei();
    let pfad = dir.path().join("app.txt");
    fs::set_permissions(&pfad, fs::Permissions::from_mode(0o755)).unwrap();
    repo.stage(&["app.txt"]).unwrap();
    repo.commit("feat: ausführbar").unwrap();
    schreibe(
        dir.path(),
        "app.txt",
        &zeilen(&[(2, "oben neu"), (19, "unten neu")]),
    );
    let hunks = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt")
        .hunks
        .clone();
    repo.accept_hunk("app.txt", &hunks[0].id).unwrap();
    repo.reject_hunk("app.txt", &hunks[1].id).unwrap();
    repo.commit("feat: oben").unwrap();
    assert!(repo.status().unwrap().is_empty());
    let rechte = fs::metadata(&pfad).unwrap().permissions().mode();
    assert_eq!(rechte & 0o111, 0o111);
}

#[test]
fn annahme_zuruecknehmen_holt_den_abschnitt_zurueck_in_die_pruefung() {
    let (_dir, repo) = zwei_abschnitte();
    let hunks = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt")
        .hunks
        .clone();
    repo.accept_hunk("app.txt", &hunks[0].id).unwrap();
    repo.accept_hunk("app.txt", &hunks[1].id).unwrap();

    repo.unaccept_hunk("app.txt", &hunks[1].id).unwrap();

    let angenommen = repo.review(ReviewSide::Accepted).unwrap();
    assert_eq!(datei(&angenommen, "app.txt").hunks.len(), 1);
    assert_eq!(datei(&angenommen, "app.txt").hunks[0].id, hunks[0].id);
    let offen = repo.review(ReviewSide::Open).unwrap();
    assert_eq!(datei(&offen, "app.txt").hunks[0].id, hunks[1].id);
}

#[test]
fn neue_datei_wird_als_ganzes_angenommen() {
    let (_dir, repo) = repo_mit_datei();
    schreibe(_dir.path(), "neu.txt", "a\nb\n");

    let files = repo.review(ReviewSide::Open).unwrap();
    let neu = datei(&files, "neu.txt");
    assert_eq!(neu.change, ChangeKind::Untracked);
    assert!(neu.whole_file);
    assert_eq!(neu.hunks.len(), 1);
    assert_eq!(neu.hunks[0].added, 2);

    repo.accept_hunk("neu.txt", &neu.hunks[0].id).unwrap();

    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());
    let angenommen = repo.review(ReviewSide::Accepted).unwrap();
    assert_eq!(datei(&angenommen, "neu.txt").change, ChangeKind::Added);
}

#[test]
fn neue_datei_ablehnen_loescht_sie_und_rueckgaengig_bringt_sie_zurueck() {
    let (dir, repo) = repo_mit_datei();
    schreibe(dir.path(), "neu.txt", "a\nb\n");
    let id = datei(&repo.review(ReviewSide::Open).unwrap(), "neu.txt").hunks[0]
        .id
        .clone();

    let undo = repo.reject_hunk("neu.txt", &id).unwrap();

    assert!(!dir.path().join("neu.txt").exists());
    repo.undo_reject(&undo).unwrap();
    assert_eq!(lies(dir.path(), "neu.txt"), "a\nb\n");
}

#[test]
fn geloeschte_datei_ablehnen_stellt_sie_wieder_her() {
    let (dir, repo) = repo_mit_datei();
    fs::remove_file(dir.path().join("app.txt")).unwrap();
    let files = repo.review(ReviewSide::Open).unwrap();
    let app = datei(&files, "app.txt");
    assert_eq!(app.change, ChangeKind::Deleted);

    let undo = repo.reject_hunk("app.txt", &app.hunks[0].id).unwrap();

    assert_eq!(lies(dir.path(), "app.txt"), zeilen(&[]));
    repo.undo_reject(&undo).unwrap();
    assert!(!dir.path().join("app.txt").exists());
}

#[test]
fn geloeschte_datei_annehmen_entfernt_sie_aus_dem_index() {
    let (dir, repo) = repo_mit_datei();
    fs::remove_file(dir.path().join("app.txt")).unwrap();
    let id = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt").hunks[0]
        .id
        .clone();

    repo.accept_hunk("app.txt", &id).unwrap();

    let angenommen = repo.review(ReviewSide::Accepted).unwrap();
    assert_eq!(datei(&angenommen, "app.txt").change, ChangeKind::Deleted);
    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());
}

#[test]
fn unbekannter_abschnitt_ist_ein_klarer_fehler() {
    let (_dir, repo) = zwei_abschnitte();

    let err = repo.accept_hunk("app.txt", "gibt-es-nicht").unwrap_err();

    assert!(matches!(err, GitError::HunkNotFound(_)), "{err:?}");
}

#[test]
fn pfade_ausserhalb_des_repos_werden_abgewiesen() {
    let (_dir, repo) = zwei_abschnitte();

    assert!(matches!(
        repo.reject_hunk("../app.txt", "x").unwrap_err(),
        GitError::InvalidPath(_)
    ));
}

#[test]
fn kommentare_werden_im_repo_gemerkt_und_lassen_sich_entfernen() {
    let (_dir, repo) = zwei_abschnitte();
    let hunk = datei(&repo.review(ReviewSide::Open).unwrap(), "app.txt").hunks[0].clone();

    let note = repo
        .add_review_note(NewReviewNote {
            path: "app.txt".into(),
            hunk: Some(hunk.id.clone()),
            line: Some(2),
            excerpt: "oben neu".into(),
            text: "Bitte einen sprechenderen Text.".into(),
        })
        .unwrap();
    repo.add_review_note(NewReviewNote {
        path: "app.txt".into(),
        hunk: None,
        line: None,
        excerpt: String::new(),
        text: "Fehlt ein Test.".into(),
    })
    .unwrap();

    let wieder = Repo::open(_dir.path()).unwrap();
    assert_eq!(wieder.review_notes().unwrap().len(), 2);
    wieder.remove_review_note(&note.id).unwrap();
    assert_eq!(wieder.review_notes().unwrap().len(), 1);
    wieder.clear_review_notes().unwrap();
    assert!(wieder.review_notes().unwrap().is_empty());
}

#[test]
fn leerer_kommentar_wird_abgewiesen() {
    let (_dir, repo) = zwei_abschnitte();

    let err = repo
        .add_review_note(NewReviewNote {
            path: "app.txt".into(),
            hunk: None,
            line: None,
            excerpt: String::new(),
            text: "   ".into(),
        })
        .unwrap_err();

    assert!(matches!(err, GitError::EmptyNote));
}

#[test]
fn rueckmeldung_an_den_agenten_nennt_datei_zeile_und_auszug() {
    let (_dir, repo) = zwei_abschnitte();
    repo.add_review_note(NewReviewNote {
        path: "app.txt".into(),
        hunk: None,
        line: Some(2),
        excerpt: "oben neu".into(),
        text: "Bitte einen sprechenderen Text.".into(),
    })
    .unwrap();
    repo.add_review_note(NewReviewNote {
        path: "lib.rs".into(),
        hunk: None,
        line: None,
        excerpt: String::new(),
        text: "Fehlt ein Test.".into(),
    })
    .unwrap();

    let prompt = feedback_prompt(&repo.review_notes().unwrap());

    assert!(prompt.contains("1. app.txt, Zeile 2"), "{prompt}");
    assert!(prompt.contains("> oben neu"), "{prompt}");
    assert!(
        prompt.contains("Bitte einen sprechenderen Text."),
        "{prompt}"
    );
    assert!(prompt.contains("2. lib.rs\n"), "{prompt}");
    assert!(feedback_prompt(&[]).is_empty());
}

#[test]
fn binaerdatei_wird_als_ganzes_geprueft() {
    let (dir, repo) = repo_mit_datei();
    fs::write(dir.path().join("bild.bin"), [0u8, 1, 2, 0, 255]).unwrap();
    repo.stage(&["bild.bin"]).unwrap();
    repo.commit("feat: bild").unwrap();
    fs::write(dir.path().join("bild.bin"), [0u8, 9, 9, 0, 255]).unwrap();

    let files = repo.review(ReviewSide::Open).unwrap();
    let bild = datei(&files, "bild.bin");
    assert!(bild.binary && bild.whole_file);
    assert_eq!(bild.hunks.len(), 1);

    let undo = repo.reject_hunk("bild.bin", &bild.hunks[0].id).unwrap();
    assert_eq!(
        fs::read(dir.path().join("bild.bin")).unwrap(),
        vec![0u8, 1, 2, 0, 255]
    );
    repo.undo_reject(&undo).unwrap();
    let id = datei(&repo.review(ReviewSide::Open).unwrap(), "bild.bin").hunks[0]
        .id
        .clone();
    repo.accept_hunk("bild.bin", &id).unwrap();
    assert!(repo.review(ReviewSide::Open).unwrap().is_empty());
}

#[test]
fn neue_datei_im_unterordner_wird_gefunden() {
    let (dir, repo) = repo_mit_datei();
    fs::create_dir_all(dir.path().join("src/neu")).unwrap();
    schreibe(dir.path(), "src/neu/mod.rs", "fn a() {}\n");

    let files = repo.review(ReviewSide::Open).unwrap();

    assert_eq!(datei(&files, "src/neu/mod.rs").hunks.len(), 1);
}

/// Unter Windows die übliche Einstellung: Beim Zurücksetzen schreibt Git CRLF, wo der Agent LF
/// schrieb. Die Datei ist dann länger als beim Commit, geändert ist nichts.
#[test]
fn abgelehntes_ist_auch_mit_windows_zeilenenden_erledigt() {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    git2::Repository::open(dir.path())
        .unwrap()
        .config()
        .unwrap()
        .set_str("core.autocrlf", "true")
        .unwrap();
    schreibe(dir.path(), "app.txt", &zeilen(&[]));
    schreibe(dir.path(), "echt.txt", "alt\n");
    repo.stage(&["app.txt", "echt.txt"]).unwrap();
    repo.commit("feat: start").unwrap();
    schreibe(dir.path(), "app.txt", &zeilen(&[(2, "neu")]));
    schreibe(dir.path(), "echt.txt", "neu\n");

    let offen = repo.review(ReviewSide::Open).unwrap();
    repo.reject_hunk("app.txt", &datei(&offen, "app.txt").hunks[0].id)
        .unwrap();

    assert_eq!(
        fs::read_to_string(dir.path().join("app.txt")).unwrap(),
        zeilen(&[]).replace('\n', "\r\n")
    );
    let pfade = |files: Vec<ReviewFile>| files.into_iter().map(|f| f.path).collect::<Vec<_>>();
    assert_eq!(pfade(repo.review(ReviewSide::Open).unwrap()), ["echt.txt"]);
    let status: Vec<_> = repo.status().unwrap().into_iter().map(|c| c.path).collect();
    assert_eq!(status, ["echt.txt"]);
}

#[test]
#[cfg(unix)]
fn undo_reject_blockt_symlink_eltern_blatt_symlinks_und_git() {
    let (dir, repo) = repo_mit_datei();
    let outside = TempDir::new().unwrap();
    let victim = outside.path().join("ziel.txt");
    fs::write(&victim, "original").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("ausbruch")).unwrap();
    std::os::unix::fs::symlink(&victim, dir.path().join("blatt")).unwrap();

    for path in ["ausbruch/ziel.txt", "blatt", ".GIT/config", "sub/.Git/HEAD"] {
        assert!(
            matches!(
                repo.undo_reject(&devwerft_core::git::RejectUndo {
                    path: path.into(),
                    content: Some(b"ueberschrieben".to_vec()),
                }),
                Err(devwerft_core::git::GitError::InvalidPath(_))
            ),
            "Some sollte blocken: {path}"
        );
        assert!(
            matches!(
                repo.undo_reject(&devwerft_core::git::RejectUndo {
                    path: path.into(),
                    content: None,
                }),
                Err(devwerft_core::git::GitError::InvalidPath(_))
            ),
            "None sollte blocken: {path}"
        );
    }
    assert_eq!(fs::read_to_string(&victim).unwrap(), "original");
}
