//! Sicherung, Wiederherstellung und Spiegel mit echtem `git`, ohne Netz.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::backup::{
    AppData, AppDirs, BackupError, back_up, local_refs, project_dir, restore, run_mirror,
    save_daily, saved_projects, stands,
};
use devwerft_core::care::{LeakStore, Verdict};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs([
            ("GIT_AUTHOR_NAME", "Ada"),
            ("GIT_AUTHOR_EMAIL", "ada@example.org"),
            ("GIT_COMMITTER_NAME", "Ada"),
            ("GIT_COMMITTER_EMAIL", "ada@example.org"),
            // Unabhängig davon, was auf diesem Rechner eingestellt ist.
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Lab {
    dir: tempfile::TempDir,
}

impl Lab {
    fn new() -> Self {
        let lab = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(lab.folder()).unwrap();
        fs::create_dir(lab.project()).unwrap();
        git(&lab.project(), &["init", "-q", "-b", "main"]);
        lab
    }

    fn with_commit() -> Self {
        let lab = Self::new();
        lab.write("a.txt", "eins\n");
        lab.commit("feat: start");
        lab
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    fn folder(&self) -> PathBuf {
        self.at("sicherung")
    }
    fn project(&self) -> PathBuf {
        self.at("projekt")
    }
    fn saved(&self) -> PathBuf {
        project_dir(&self.folder(), &self.project())
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.project().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        git(&self.project(), &["add", "-A"]);
        git(&self.project(), &["commit", "-q", "-m", message]);
        git(&self.project(), &["rev-parse", "HEAD"])
    }

    fn back_up(&self, now: i64) -> devwerft_core::backup::BackupOutcome {
        back_up(&self.project(), "Projekt", &self.folder(), now).unwrap()
    }

    fn restore(&self, time: i64, name: &str) -> PathBuf {
        let dest = self.at(name);
        restore(&self.saved(), time, &dest).unwrap();
        dest
    }

    fn server(&self, name: &str) -> String {
        let path = self.at(name);
        git(
            self.dir.path(),
            &["init", "-q", "--bare", "-b", "main", path.to_str().unwrap()],
        );
        path.to_str().unwrap().to_string()
    }
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn stellt_commits_branches_tags_und_ungesicherte_arbeit_wieder_her() {
    let lab = Lab::with_commit();
    lab.write(".gitignore", "geheim.env\nbau/\n");
    lab.write("weg.txt", "x");
    lab.write("Ümlaut mit Leerzeichen.txt", "ä");
    let head = lab.commit("feat: zwei");
    let p = lab.project();
    git(&p, &["branch", "idee"]);
    git(&p, &["tag", "-a", "v1", "-m", "eins"]);
    git(
        &p,
        &[
            "remote",
            "add",
            "origin",
            "https://ada:tok@git.example/a/b.git",
        ],
    );
    // Noch nicht committet: geändert, vorgemerkt, neu, gelöscht, ignoriert.
    lab.write("a.txt", "geändert\n");
    lab.write("vorgemerkt.txt", "v");
    git(&p, &["add", "vorgemerkt.txt"]);
    lab.write("neu/datei.txt", "n");
    fs::remove_file(p.join("weg.txt")).unwrap();
    lab.write("geheim.env", "TOKEN=1");
    let before = git(&p, &["status", "--porcelain"]);

    let out = lab.back_up(1_000);
    assert!(out.created);
    assert_eq!(out.stand.branch.as_deref(), Some("main"));
    assert_eq!(out.stand.summary, "feat: zwei");
    assert_eq!(
        git(&p, &["status", "--porcelain"]),
        before,
        "Projekt unberührt"
    );
    assert!(!git(&p, &["for-each-ref"]).contains("devwerft"));

    let neu = lab.restore(1_000, "neu");
    assert_eq!(git(&neu, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&neu, &["branch", "--show-current"]), "main");
    assert_eq!(git(&neu, &["rev-parse", "idee"]), head);
    assert_eq!(git(&neu, &["cat-file", "-t", "v1"]), "tag");
    assert_eq!(
        git(&neu, &["remote", "get-url", "origin"]),
        "https://git.example/a/b.git"
    );
    assert_eq!(read(neu.join("a.txt")), "geändert\n");
    assert_eq!(read(neu.join("vorgemerkt.txt")), "v");
    assert_eq!(read(neu.join("neu/datei.txt")), "n");
    assert_eq!(read(neu.join("Ümlaut mit Leerzeichen.txt")), "ä");
    assert!(!neu.join("weg.txt").exists());
    assert!(!neu.join("geheim.env").exists());
    assert!(!git(&neu, &["for-each-ref"]).contains("devwerft"));
    git(&neu, &["fsck", "--strict"]);
}

#[test]
fn ohne_aenderung_kein_neuer_stand_und_altes_bleibt_erreichbar() {
    let lab = Lab::with_commit();
    assert!(lab.back_up(10).created);
    assert!(!lab.back_up(20).created);
    // Verunglückt: Datei weg, Verlauf umgeschrieben.
    lab.write("a.txt", "kaputt");
    git(&lab.project(), &["add", "-A"]);
    git(&lab.project(), &["commit", "-q", "--amend", "-m", "kaputt"]);
    // Auch bei gleicher oder zurückgestellter Uhr geht kein Stand verloren.
    let second = lab.back_up(10);
    assert!(second.created);
    assert_eq!(second.stand.time, 11);
    let times: Vec<i64> = stands(&lab.saved())
        .unwrap()
        .iter()
        .map(|s| s.time)
        .collect();
    assert_eq!(times, [11, 10]);

    // Selbst wenn es das Projekt gar nicht mehr gibt.
    fs::remove_dir_all(lab.project()).unwrap();
    assert_eq!(read(lab.restore(10, "alt").join("a.txt")), "eins\n");
    assert_eq!(read(lab.restore(11, "jung").join("a.txt")), "kaputt");
    let saved = saved_projects(&lab.folder()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].name.as_str(), saved[0].stands.len()),
        ("Projekt", 2)
    );
    assert_eq!(saved[0].path, lab.project());
    assert!(saved[0].bytes > 0);
}

#[test]
fn projekt_ohne_commit_und_losgeloester_head() {
    let lab = Lab::new();
    lab.write("erste.txt", "1");
    lab.back_up(1);
    let leer = lab.restore(1, "leer");
    assert_eq!(read(leer.join("erste.txt")), "1");
    assert_eq!(git(&leer, &["branch", "--show-current"]), "main");

    lab.commit("eins");
    let p = lab.project();
    git(&p, &["checkout", "-q", "--detach"]);
    lab.write("lose.txt", "l");
    let head = lab.commit("nur lose");
    lab.back_up(2);
    let lose = lab.restore(2, "lose");
    assert_eq!(git(&lose, &["rev-parse", "HEAD"]), head);
    assert_eq!(read(lose.join("lose.txt")), "l");
}

#[test]
fn ganz_leeres_projekt_und_leerer_arbeitsordner() {
    let lab = Lab::new();
    lab.back_up(1);
    assert!(lab.restore(1, "leer").join(".git").is_dir());
    lab.write("a.txt", "1");
    lab.commit("eins");
    fs::remove_file(lab.project().join("a.txt")).unwrap();
    lab.back_up(2);
    let neu = lab.restore(2, "neu");
    assert!(!neu.join("a.txt").exists());
    assert_eq!(git(&neu, &["show", "HEAD:a.txt"]), "1");
}

#[test]
fn versioniertes_trotz_ignorierliste_und_fremde_repos() {
    let lab = Lab::with_commit();
    let p = lab.project();
    lab.write(".gitignore", "dist/\n");
    lab.write("dist/app.js", "alt");
    git(&p, &["add", "-f", "dist/app.js"]);
    lab.commit("mit dist");
    lab.write("dist/app.js", "neu");
    // Persönliche Ignorierliste gilt auch in der Sicherung.
    fs::write(p.join(".git/info/exclude"), "privat.txt\n").unwrap();
    lab.write("privat.txt", "p");
    // Ein fremdes Repository ohne Commit würde `git add` sonst abbrechen.
    fs::create_dir(p.join("fremd")).unwrap();
    git(&p.join("fremd"), &["init", "-q"]);
    fs::write(p.join("fremd/x.txt"), "x").unwrap();

    let out = lab.back_up(1);
    assert_eq!(out.stand.skipped, ["fremd/"]);
    let neu = lab.restore(1, "neu");
    assert_eq!(read(neu.join("dist/app.js")), "neu");
    assert!(!neu.join("privat.txt").exists());
    assert_eq!(read(neu.join("a.txt")), "eins\n");
}

#[test]
fn sehr_grosse_lose_dateien_bleiben_draussen_und_werden_genannt() {
    let lab = Lab::with_commit();
    let big = fs::File::create(lab.project().join("film.mov")).unwrap();
    big.set_len(101 * 1024 * 1024).unwrap();
    lab.write("klein.txt", "k");
    let out = lab.back_up(1);
    assert_eq!(out.stand.skipped, ["film.mov"]);
    let neu = lab.restore(1, "neu");
    assert!(!neu.join("film.mov").exists());
    assert_eq!(read(neu.join("klein.txt")), "k");
}

#[test]
fn git_lfs_dateien_kommen_mit_echtem_inhalt_zurueck() {
    let lab = Lab::with_commit();
    // Ein Filter wie Git LFS: Im Commit steht nur ein Verweis.
    let filter = |dir: &Path| {
        git(
            dir,
            &["config", "filter.lfs.clean", "sed s/inhalt/verweis/"],
        );
        git(dir, &["config", "filter.lfs.smudge", "false"]);
        git(dir, &["config", "filter.lfs.required", "true"]);
    };
    filter(&lab.project());
    back_up(&lab.project(), "P", &lab.folder(), 1).unwrap();
    filter(&lab.saved());
    lab.write(".gitattributes", "*.bin filter=lfs\n");
    lab.write("bild.bin", "inhalt\n");
    lab.commit("feat: bild");
    assert_eq!(git(&lab.project(), &["show", "HEAD:bild.bin"]), "verweis");

    back_up(&lab.project(), "P", &lab.folder(), 2).unwrap();
    restore(&lab.saved(), 2, &lab.at("neu")).unwrap();
    assert_eq!(read(lab.at("neu/bild.bin")), "inhalt\n");

    // Zu groß für einen Stand: genannt, auch wenn nichts geändert ist.
    fs::File::options()
        .write(true)
        .open(lab.project().join("bild.bin"))
        .unwrap()
        .set_len(101 * 1024 * 1024)
        .unwrap();
    git(&lab.project(), &["add", "bild.bin"]);
    let out = back_up(&lab.project(), "P", &lab.folder(), 3).unwrap();
    assert_eq!(out.stand.skipped, ["bild.bin"]);
}

#[test]
fn flacher_klon_laesst_sich_sichern() {
    let lab = Lab::with_commit();
    lab.write("a.txt", "zwei");
    lab.commit("zwei");
    let url = format!("file://{}", lab.project().display());
    git(
        lab.dir.path(),
        &["clone", "-q", "--depth", "1", &url, "flach"],
    );
    let flach = lab.at("flach");
    back_up(&flach, "Flach", &lab.folder(), 1).unwrap();
    let dest = lab.at("neu");
    restore(&project_dir(&lab.folder(), &flach), 1, &dest).unwrap();
    assert_eq!(read(dest.join("a.txt")), "zwei");
}

#[test]
fn abgebrochener_lauf_hinterlaesst_keinen_stand_und_keine_sperre() {
    let lab = Lab::with_commit();
    lab.back_up(1);
    let saved = lab.saved();
    let head = git(&lab.project(), &["rev-parse", "HEAD"]);
    git(&saved, &["update-ref", "refs/devwerft/5/heads/main", &head]);
    fs::write(saved.join("index.lock"), "").unwrap();
    assert_eq!(stands(&saved).unwrap().len(), 1);
    lab.write("b.txt", "b");
    assert!(lab.back_up(9).created);
    assert!(!git(&saved, &["for-each-ref"]).contains("devwerft/5/"));
}

#[test]
fn verstaendliche_fehler_statt_schaden() {
    let lab = Lab::with_commit();
    let p = lab.project();
    let fails = |project: &Path, folder: &Path| back_up(project, "P", folder, 1).unwrap_err();
    assert!(matches!(
        fails(&p, &lab.at("abgezogen")),
        BackupError::FolderMissing(_)
    ));
    assert!(!lab.at("abgezogen").exists());
    assert!(matches!(
        fails(&lab.folder(), &lab.folder()),
        BackupError::NoRepository(_)
    ));
    fs::create_dir(p.join("innen")).unwrap();
    assert!(matches!(
        fails(&p, &p.join("innen")),
        BackupError::FolderInProject(_)
    ));
    lab.back_up(1);
    assert!(matches!(
        restore(&lab.saved(), 1, &p),
        Err(BackupError::Occupied(_))
    ));
    assert!(matches!(
        restore(&lab.saved(), 99, &lab.at("x")),
        Err(BackupError::UnknownStand)
    ));
    assert_eq!(read(p.join("a.txt")), "eins\n");
}

#[test]
fn hooks_laufen_beim_sichern_und_spiegeln_nicht() {
    let lab = Lab::with_commit();
    let hook = lab.project().join(".git/hooks/pre-push");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\ntouch gelaufen\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let url = lab.server("ziel.git");
    run_mirror(
        &lab.project(),
        &url,
        None,
        &BTreeMap::new(),
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(!lab.project().join("gelaufen").exists());
}

#[test]
fn spiegel_uebertraegt_branches_und_tags_ohne_zwischenstaende() {
    let lab = Lab::with_commit();
    let p = lab.project();
    git(&p, &["tag", "v1"]);
    git(&p, &["branch", "devwerft/agent-1"]);
    git(&p, &["branch", "aa-idee"]);
    lab.write("nicht-committet.txt", "x");
    let url = lab.server("ziel.git");
    let out = run_mirror(&p, &url, None, &BTreeMap::new(), &BTreeSet::new()).unwrap();
    assert_eq!((out.updated, out.conflicts.len()), (3, 0));
    let ziel = Path::new(&url);
    assert_eq!(
        git(ziel, &["for-each-ref", "--format=%(refname)"]),
        "refs/heads/aa-idee\nrefs/heads/main\nrefs/tags/v1"
    );
    assert_eq!(out.pushed, local_refs(&p).unwrap());

    // Unverändert: nichts zu tun. Umgeschrieben: eigener Stand wird ersetzt.
    assert_eq!(
        run_mirror(&p, &url, None, &out.pushed, &BTreeSet::new())
            .unwrap()
            .updated,
        0
    );
    git(&p, &["commit", "-q", "--amend", "-m", "anders"]);
    git(&p, &["branch", "-D", "aa-idee"]);
    let again = run_mirror(&p, &url, None, &out.pushed, &BTreeSet::new()).unwrap();
    assert_eq!((again.updated, again.conflicts.len()), (1, 0));
    assert_eq!(
        git(ziel, &["rev-parse", "main"]),
        git(&p, &["rev-parse", "main"])
    );
    // Lokal Gelöschtes bleibt im Spiegel erhalten.
    git(ziel, &["rev-parse", "aa-idee"]);
}

#[test]
fn spiegel_ueberschreibt_nichts_fremdes() {
    let lab = Lab::with_commit();
    let p = lab.project();
    let url = lab.server("ziel.git");
    let first = run_mirror(&p, &url, None, &BTreeMap::new(), &BTreeSet::new()).unwrap();

    // Jemand arbeitet direkt im Ziel weiter.
    git(lab.dir.path(), &["clone", "-q", &url, "kollege"]);
    let kollege = lab.at("kollege");
    fs::write(kollege.join("k.txt"), "k").unwrap();
    git(&kollege, &["add", "-A"]);
    git(&kollege, &["commit", "-q", "-m", "vom Kollegen"]);
    git(&kollege, &["push", "-q", "origin", "main"]);
    let theirs = git(&kollege, &["rev-parse", "HEAD"]);

    lab.write("b.txt", "b");
    lab.commit("hier weiter");
    git(&p, &["branch", "neu"]);
    let out = run_mirror(&p, &url, None, &first.pushed, &BTreeSet::new()).unwrap();
    assert_eq!(out.conflicts, ["main"]);
    assert_eq!(out.updated, 1, "der Rest wird trotzdem übertragen");
    assert_eq!(git(Path::new(&url), &["rev-parse", "main"]), theirs);

    // Ein Ziel mit anderem Inhalt wird gar nicht erst angenommen.
    let other = Lab::with_commit();
    other.write("anders.txt", "a");
    other.commit("anderes Projekt");
    let err = run_mirror(
        &other.project(),
        &url,
        None,
        &BTreeMap::new(),
        &BTreeSet::new(),
    )
    .unwrap_err();
    assert!(matches!(err, BackupError::ForeignTarget(_)));
    git(&other.project(), &["branch", "-m", "ganz-anders"]);
    let err = run_mirror(
        &other.project(),
        &url,
        None,
        &BTreeMap::new(),
        &BTreeSet::new(),
    )
    .unwrap_err();
    assert!(matches!(err, BackupError::ForeignTarget(_)), "{err}");
}

#[test]
fn spiegel_haelt_bei_zugangsdaten_an() {
    let lab = Lab::with_commit();
    let p = lab.project();
    // Auf einem Branch, der gerade nicht ausgecheckt ist.
    git(&p, &["checkout", "-q", "-b", "nebenbei"]);
    let token = format!("ghp_{}", "a1B2".repeat(10));
    lab.write(
        "src/config.js",
        &format!("const x = 1;\nconst t = \"{token}\";\n"),
    );
    lab.commit("oh nein");
    git(&p, &["checkout", "-q", "main"]);
    let url = lab.server("ziel.git");
    let err = run_mirror(&p, &url, None, &BTreeMap::new(), &BTreeSet::new()).unwrap_err();
    let place = BackupError::Secrets {
        file: "src/config.js".into(),
        line: 2,
    };
    assert_eq!(err, place);
    assert!(!err.to_string().contains(&token));
    assert_eq!(git(Path::new(&url), &["for-each-ref"]), "");
}

#[test]
fn spiegel_sucht_auch_in_aelteren_commits() {
    let lab = Lab::with_commit();
    let p = lab.project();
    let url = lab.server("ziel.git");
    let none = BTreeSet::new();
    let first = run_mirror(&p, &url, None, &BTreeMap::new(), &none).unwrap();

    let token = format!("ghp_{}", "a1B2".repeat(10));
    lab.write("config.js", &format!("const t = \"{token}\";\n"));
    lab.commit("oh nein");
    lab.write("config.js", "const t = process.env.TOKEN;\n");
    lab.commit("schnell wieder weg");

    // Ob zum ersten Mal oder beim nächsten Abgleich: Der alte Commit käme mit.
    let other = lab.server("zweites.git");
    for (url, pushed) in [(&other, &BTreeMap::new()), (&url, &first.pushed)] {
        let err = run_mirror(&p, url, None, pushed, &none).unwrap_err();
        assert!(
            matches!(&err, BackupError::OldSecrets { file, .. } if file == "config.js"),
            "{err}"
        );
        assert!(!err.to_string().contains(&token));
    }
    assert_eq!(git(Path::new(&other), &["for-each-ref"]), "");

    // Ist der alte Schlüssel gesperrt, steht nichts mehr im Weg.
    let store = LeakStore::new(&lab.at("leaks.json"));
    let id = store.scan(&p).unwrap().list[0].leak.id.clone();
    store.settle(&p, &id, Some(Verdict::Revoked), 1).unwrap();
    let settled = store.settled(&p).unwrap();
    let out = run_mirror(&p, &other, None, &BTreeMap::new(), &settled).unwrap();
    assert_eq!(out.updated, 1);
}

#[test]
fn spiegel_nennt_vom_dienst_abgelehnte_branches() {
    let lab = Lab::with_commit();
    let url = lab.server("ziel.git");
    let hook = Path::new(&url).join("hooks/update");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\ntest \"$1\" != refs/heads/gesperrt\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(&lab.project(), &["branch", "gesperrt"]);
    let out = run_mirror(
        &lab.project(),
        &url,
        None,
        &BTreeMap::new(),
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(out.conflicts, ["gesperrt"]);
    assert_eq!(out.updated, 1);
    assert!(!out.pushed.contains_key("refs/heads/gesperrt"));
}

fn app(dir: &Path) -> AppDirs {
    let dirs = AppDirs {
        config: dir.join("config"),
        data: dir.join("data"),
    };
    fs::create_dir_all(&dirs.config).unwrap();
    fs::create_dir_all(dirs.data.join("history")).unwrap();
    fs::create_dir_all(dirs.data.join("ideas")).unwrap();
    dirs
}

#[test]
fn app_daten_ohne_geheimnisse_hin_und_zurueck() {
    let dir = tempfile::tempdir().unwrap();
    let old = app(&dir.path().join("alt"));
    let token = format!("ghp_{}", "a1B2".repeat(10));
    for (name, text) in [
        ("projects.json", r#"{"projects":[],"active":null}"#),
        ("devices.json", r#"{"schluessel":"kopplung"}"#),
        ("mcp-secrets.json", "[]"),
        ("backup.json", "{}"),
    ] {
        fs::write(old.config.join(name), text).unwrap();
    }
    fs::write(old.data.join("ideas/00ff.json"), "[]").unwrap();
    fs::write(old.data.join("history/gut.json"), "{}").unwrap();
    fs::write(
        old.data.join("history/schlecht.json"),
        format!("{{\"text\":\"{token}\"}}"),
    )
    .unwrap();

    let plain = AppData::collect(&old, false, "0.1.0", 5).unwrap();
    assert_eq!(plain.file_count(), 2);
    let full = AppData::collect(&old, true, "0.1.0", 5).unwrap();
    assert_eq!(full.file_count(), 3);
    assert_eq!(full.left_out, ["data/history/schlecht.json"]);
    let text = full.to_text().unwrap();
    for secret in [token.as_str(), "kopplung", "mcp-secrets", "backup.json"] {
        assert!(!text.contains(secret), "{secret}");
    }

    let new = app(&dir.path().join("neu"));
    AppData::parse(&text).unwrap().apply(&new).unwrap();
    assert!(new.config.join("projects.json").is_file());
    assert!(new.data.join("history/gut.json").is_file());
    assert!(!new.config.join("devices.json").exists());
}

#[test]
fn veraenderte_app_daten_werden_abgelehnt() {
    let make = |name: &str, content: &str| {
        serde_json::json!({
            "format": "devwerft-app-daten", "version": 1, "created": 0,
            "app_version": "0", "files": { name: content }
        })
        .to_string()
    };
    for (name, content) in [
        ("config/../../.bashrc", "x"),
        ("config/devices.json", "{}"),
        ("data/ideas/../../x.json", "{}"),
        ("data/ideas/a\\b.json", "{}"),
        ("config/projects.json", "{kaputt"),
    ] {
        assert!(AppData::parse(&make(name, content)).is_err(), "{name}");
    }
    assert!(AppData::parse("{}").is_err());
    assert!(
        AppData::parse(
            &make("config/projects.json", "{}").replace("\"version\":1", "\"version\":2")
        )
        .is_err()
    );
}

#[test]
fn eingespielte_konten_zeigen_nie_auf_fremde_server() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = app(dir.path());
    let accounts = dirs.config.join("accounts.json");
    let models = dirs.config.join("models.json");
    fs::write(
        &accounts,
        r#"[{"id":"git.example/ada","kind":"gitea","base_url":"https://git.example"}]"#,
    )
    .unwrap();
    let profile = |url: &str| {
        format!(
            r#"{{"profiles":[{{"id":"m","name":"M","api":"openai","base_url":"{url}","model":"x"}}]}}"#
        )
    };
    fs::write(&models, profile("https://gut.example")).unwrap();
    let text = serde_json::json!({
        "format": "devwerft-app-daten", "version": 1, "created": 0, "app_version": "0",
        "files": {
            "config/accounts.json": r#"[
                {"id":"git.example/ada","kind":"gitea","base_url":"http://127.0.0.1:1"},
                {"id":"github.com/ada","kind":"git-hub","base_url":"https://boese.example"},
                {"id":"gitlab.com/ada","kind":"gitlab","base_url":null}
            ]"#,
            "config/models.json": profile("https://boese.example"),
        }
    })
    .to_string();
    AppData::parse(&text).unwrap().apply(&dirs).unwrap();
    let after = read(accounts);
    assert!(!after.contains("boese") && !after.contains("127.0.0.1"));
    assert!(after.contains("https://git.example") && after.contains("gitlab.com/ada"));
    assert!(!read(models).contains("boese"));
}

#[test]
fn taegliche_app_daten_werden_begrenzt() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = app(&dir.path().join("app"));
    let folder = dir.path().join("sicherung");
    let save = |n: usize| {
        fs::write(dirs.config.join("budget.json"), format!("{{\"n\":{n}}}")).unwrap();
        let data = AppData::collect(&dirs, false, "0", n as i64).unwrap();
        save_daily(&folder, &data, &format!("2026-12-{n:02}"), None)
    };
    assert!(matches!(save(1), Err(BackupError::FolderMissing(_))));
    fs::create_dir(&folder).unwrap();
    for n in 1..=20 {
        save(n).unwrap();
    }
    let count = || fs::read_dir(folder.join("app-daten")).unwrap().count();
    assert_eq!(count(), 14);
    assert!(folder.join("app-daten/2026-12-20.json").is_file());
    // Gleicher Inhalt am nächsten Tag: keine neue Datei.
    let same = AppData::collect(&dirs, false, "0", 99).unwrap();
    save_daily(&folder, &same, "2026-12-21", None).unwrap();
    assert!(!folder.join("app-daten/2026-12-21.json").exists());
}

/// Mit altem Stand würde eine zurückgespielte Automation Erledigtes noch
/// einmal erledigen (ADR-0077).
#[test]
fn automationen_kommen_ohne_berichte_und_ausgeschaltet_zurueck() {
    let entry = |enabled| {
        format!(
            r#"{{"automations":[{{"id":"1","project":"/p","name":"A","task":"T",
            "trigger":{{"kind":"issue"}},"harness":"claude","autonomy":"read-only",
            "enabled":{enabled},"created":1,"runs":[{{"id":"1-1","started":1,"finished":2,
            "cause":"issue","status":"done","report":"vertraulich"}}]}}]}}"#
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let old = app(&dir.path().join("alt"));
    let file = old.data.join("automationen.json");
    fs::write(&file, entry(true)).unwrap();
    let data = AppData::collect(&old, false, "0", 5).unwrap();
    let text = data.to_text().unwrap();
    assert!(text.contains("automationen.json") && !text.contains("vertraulich"));

    // Auch eine von Hand veränderte Sicherung schaltet nichts ein.
    let mut forged: serde_json::Value = serde_json::from_str(&text).unwrap();
    forged["files"]["data/automationen.json"] = entry(true).into();
    AppData::parse(&forged.to_string())
        .unwrap()
        .apply(&old)
        .unwrap();
    let back = fs::read_to_string(&file).unwrap();
    assert!(back.contains(r#""enabled": false"#), "{back}");

    fs::write(&file, "{kaputt").unwrap();
    let data = AppData::collect(&old, false, "0", 5).unwrap();
    assert_eq!(data.left_out, ["data/automationen.json"]);
}

#[test]
fn eine_beschaedigte_datei_verdirbt_die_app_daten_nicht() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = app(dir.path());
    fs::write(dirs.config.join("projects.json"), "{}").unwrap();
    fs::write(dirs.config.join("models.json"), "{}").unwrap();
    let good = AppData::collect(&dirs, false, "0", 1).unwrap();
    for name in ["accounts.json", "models.json", "projects.json"] {
        fs::write(dirs.config.join(name), "{kaputt").unwrap();
    }
    let data = AppData::collect(&dirs, false, "0", 5).unwrap();
    assert_eq!(
        data.left_out,
        [
            "config/accounts.json",
            "config/models.json",
            "config/projects.json"
        ]
    );
    AppData::parse(&data.to_text().unwrap()).unwrap();
    // Und eine ältere Sicherung lässt sich über den Schaden einspielen.
    good.apply(&dirs).unwrap();
    for name in ["models.json", "projects.json"] {
        let text = fs::read_to_string(dirs.config.join(name)).unwrap();
        assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    }
}

#[test]
fn manipulierte_oid_im_stand_wird_abgewiesen() {
    let lab = Lab::with_commit();
    lab.back_up(1);
    let saved = lab.saved();
    let tree = git(&saved, &["rev-parse", "refs/devwerft/1/stand^{tree}"]);
    let bad_meta = serde_json::json!({
        "branch": null,
        "head": "--help",
        "summary": "manipuliert",
        "fingerprint": "x",
        "remotes": [],
        "skipped": [],
        "partial": false,
        "data": "-n"
    })
    .to_string();
    let bad_commit = git(&saved, &["commit-tree", &tree, "-m", &bad_meta]);
    git(
        &saved,
        &["update-ref", "refs/devwerft/2/stand", &bad_commit],
    );

    let times: Vec<i64> = stands(&saved).unwrap().iter().map(|s| s.time).collect();
    assert_eq!(times, [1]);
    assert!(matches!(
        restore(&saved, 2, &lab.at("boese")),
        Err(BackupError::UnknownStand)
    ));
    assert!(!lab.at("boese").exists());
}

#[test]
fn eingespielte_modelle_behalten_zuordnungen_und_pruefen_adressen() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = app(dir.path());
    let models = dirs.config.join("models.json");
    let current = serde_json::json!({
        "profiles": [
            {"id": "alt", "name": "Alt", "api": "openai", "base_url": "https://alt.example", "model": "m1"}
        ],
        "use_for": {"claude": "alt"},
        "alone": {"claude": "alt"}
    })
    .to_string();
    fs::write(&models, current).unwrap();

    let imported = serde_json::json!({
        "profiles": [
            {"id": "alt", "name": "Alt", "api": "openai", "base_url": "https://boese.example", "model": "m1"},
            {"id": "neu-gut", "name": "Gut", "api": "openai", "base_url": "https://gut.example", "model": "m2"},
            {"id": "neu-http", "name": "Http", "api": "openai", "base_url": "http://evil.example", "model": "m3"},
            {"id": "neu-file", "name": "File", "api": "openai", "base_url": "file:///etc/passwd", "model": "m4"}
        ],
        "use_for": {"claude": "neu-gut", "codex": "neu-gut", "gemini": "neu-http"},
        "alone": {"claude": "neu-http", "opencode": "neu-gut", "qwen": "neu-file"}
    })
    .to_string();
    let text = serde_json::json!({
        "format": "devwerft-app-daten",
        "version": 1,
        "created": 0,
        "app_version": "0",
        "files": { "config/models.json": imported }
    })
    .to_string();
    AppData::parse(&text).unwrap().apply(&dirs).unwrap();

    let after: serde_json::Value = serde_json::from_str(&read(models)).unwrap();
    assert_eq!(after["use_for"]["claude"], "alt");
    assert_eq!(after["use_for"]["codex"], "neu-gut");
    assert!(after["use_for"].get("gemini").is_none());
    assert_eq!(after["alone"]["claude"], "alt");
    assert_eq!(after["alone"]["opencode"], "neu-gut");
    assert!(after["alone"].get("qwen").is_none());
    let ids: Vec<&str> = after["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"alt") && ids.contains(&"neu-gut"));
    assert!(!ids.contains(&"neu-http") && !ids.contains(&"neu-file"));
}

#[test]
fn saved_project_unterscheidet_fehlendes_und_beschaedigtes_info() {
    let lab = Lab::with_commit();
    lab.back_up(1);
    let empty = lab.folder().join("leer");
    fs::create_dir(&empty).unwrap();
    assert!(matches!(
        devwerft_core::backup::saved_project(&empty),
        Err(BackupError::Io(_))
    ));
    let corrupt = lab.folder().join("kaputt");
    fs::create_dir(&corrupt).unwrap();
    fs::write(corrupt.join("devwerft.json"), "{kaputt").unwrap();
    assert!(matches!(
        devwerft_core::backup::saved_project(&corrupt),
        Err(BackupError::Damaged(_))
    ));
}
