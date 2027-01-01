//! Geschützte Sicherungen und die Probe des Rückwegs (ADR-0132), mit echtem `git`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::backup::{
    AppData, AppDirs, BackupError, DAILY_FOLDER, Key, SavedProject, back_up, back_up_sealed, locks,
    open_text, place_lock, project_dir, rehearse, restore, restore_sealed, save_daily,
    saved_projects, seal_folder, sealed_dir, sealed_projects, set_aside, stands, unsealed,
};

const DAY: i64 = 86_400;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs([
            ("GIT_AUTHOR_NAME", "Ada"),
            ("GIT_AUTHOR_EMAIL", "ada@example.org"),
            ("GIT_COMMITTER_NAME", "Ada"),
            ("GIT_COMMITTER_EMAIL", "ada@example.org"),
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
    key: Key,
}

impl Lab {
    fn new() -> Self {
        let lab = Self {
            dir: tempfile::tempdir().unwrap(),
            key: Key::generate(),
        };
        for dir in [lab.folder(), lab.project(), lab.work()] {
            fs::create_dir(dir).unwrap();
        }
        git(&lab.project(), &["init", "-q", "-b", "main"]);
        lab.write("geheimplan.txt", "streng geheimer Inhalt\n");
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
    fn work(&self) -> PathBuf {
        self.at("arbeit")
    }
    fn sealed(&self) -> PathBuf {
        sealed_dir(&self.folder(), &self.project(), &self.key)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.project().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        git(&self.project(), &["add", "-A"]);
        git(&self.project(), &["commit", "-q", "-m", message]);
        git(&self.project(), &["rev-parse", "HEAD"])
    }

    fn back_up(&self, now: i64) -> bool {
        self.try_back_up(now).unwrap()
    }

    fn try_back_up(&self, now: i64) -> Result<bool, BackupError> {
        let (project, folder, work) = (self.project(), self.folder(), self.work());
        back_up_sealed(&project, "Projekt", &folder, now, &self.key, &work).map(|o| o.created)
    }

    fn back_up_open(&self, now: i64) {
        back_up(&self.project(), "Projekt", &self.folder(), now).unwrap();
    }

    fn restore(&self, time: i64, name: &str) -> PathBuf {
        let dest = self.at(name);
        restore_sealed(&self.sealed(), &self.key, time, &dest).unwrap();
        dest
    }

    fn saved(&self) -> SavedProject {
        let keys = [self.key.clone()];
        let (mut list, locked) = sealed_projects(&self.folder(), &keys).unwrap();
        assert_eq!((list.len(), locked), (1, 0));
        list.remove(0)
    }

    fn rehearse(&self, saved: &SavedProject) -> Result<i64, BackupError> {
        let result = rehearse(saved, Some(&self.key), &self.work()).map(|s| s.time);
        assert_eq!(
            fs::read_dir(self.work()).unwrap().count(),
            0,
            "Von der Probe bleibt nichts liegen"
        );
        result
    }
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

/// Alle Dateien unter `dir` mit Pfad und Inhalt.
fn everything(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(everything(&path));
        } else {
            found.push((path.clone(), fs::read(&path).unwrap()));
        }
    }
    found
}

fn flip(file: &Path) {
    let mut bytes = fs::read(file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    let mut rights = fs::metadata(file).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    rights.set_readonly(false);
    fs::set_permissions(file, rights).unwrap();
    fs::write(file, bytes).unwrap();
}

#[test]
fn staende_kommen_mit_branches_und_loser_arbeit_zurueck() {
    let lab = Lab::new();
    git(&lab.project(), &["tag", "v1"]);
    git(&lab.project(), &["branch", "neben"]);
    lab.write("lose.txt", "noch nicht committet\n");
    assert!(lab.back_up(1000));
    assert!(!lab.back_up(2000), "ohne Änderung kein neuer Stand");

    // Umgeschriebener Verlauf: Der alte Stand braucht das Projekt nicht mehr.
    let old = git(&lab.project(), &["rev-parse", "HEAD"]);
    lab.write("geheimplan.txt", "neu\n");
    git(&lab.project(), &["add", "-A"]);
    git(&lab.project(), &["commit", "-q", "--amend", "-m", "neu"]);
    git(&lab.project(), &["branch", "-D", "neben"]);
    git(&lab.project(), &["tag", "-d", "v1"]);
    git(
        &lab.project(),
        &["reflog", "expire", "--expire=now", "--all"],
    );
    git(&lab.project(), &["gc", "-q", "--prune=now"]);
    assert!(lab.back_up(3000));

    let first = lab.restore(1000, "erster");
    assert_eq!(
        read(first.join("geheimplan.txt")),
        "streng geheimer Inhalt\n"
    );
    assert_eq!(read(first.join("lose.txt")), "noch nicht committet\n");
    assert_eq!(
        git(&first, &["rev-parse", "HEAD", "v1^{}", "neben"]),
        format!("{old}\n{old}\n{old}")
    );
    assert_eq!(git(&first, &["status", "--porcelain"]), "?? lose.txt");
    assert_eq!(
        read(lab.restore(3000, "zweiter").join("geheimplan.txt")),
        "neu\n"
    );

    let saved = lab.saved();
    assert_eq!((saved.name.as_str(), saved.encrypted), ("Projekt", true));
    assert_eq!(
        saved.stands.iter().map(|s| s.time).collect::<Vec<_>>(),
        [3000, 1000]
    );
    assert_eq!(lab.rehearse(&saved), Ok(3000));
}

#[test]
fn ohne_passwort_ist_nichts_lesbar() {
    let lab = Lab::new();
    lab.back_up(1000);
    place_lock(
        &lab.folder(),
        lab.key.id(),
        &lab.key.lock("ein langes Passwort").unwrap(),
    )
    .unwrap();
    for (path, bytes) in everything(&lab.folder()) {
        let name = path
            .strip_prefix(lab.folder())
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        assert!(
            !name.contains("projekt") && !name.contains("geheim"),
            "{name}"
        );
        assert!(bytes.starts_with(b"age-encryption.org/"), "{name}");
        for word in [
            "geheim",
            "Projekt",
            "projekt",
            "refs/heads",
            "ada@example.org",
            "geheimplan",
            "AGE-SECRET",
        ] {
            assert!(
                !bytes.windows(word.len()).any(|w| w == word.as_bytes()),
                "{name}: {word}"
            );
        }
    }
    // Ein anderer Rechner: Der Ordner allein sagt nur, dass etwas verschlossen ist.
    assert_eq!(sealed_projects(&lab.folder(), &[]).unwrap(), (vec![], 1));
    assert_eq!(
        rehearse(&lab.saved(), None, &lab.work()),
        Err(BackupError::Locked)
    );
    let locked = &locks(&lab.folder())[lab.key.id()][0];
    assert_eq!(
        Key::unlock(locked, "ein falsches Passwort").unwrap_err(),
        BackupError::WrongPassword
    );
    let key = Key::unlock(locked, "ein langes Passwort").unwrap();
    assert_eq!(sealed_projects(&lab.folder(), &[key]).unwrap().0.len(), 1);
}

#[test]
fn eine_beschaedigte_geschuetzte_sicherung_faellt_bei_der_probe_auf() {
    let lab = Lab::new();
    lab.back_up(1000);
    let saved = lab.saved();
    assert_eq!(lab.rehearse(&saved), Ok(1000));

    for name in ["000001.pack.age", "000001.liste.age"] {
        let file = lab.sealed().join(name);
        let good = fs::read(&file).unwrap();
        flip(&file);
        assert_eq!(lab.rehearse(&saved), Err(BackupError::Damaged(name.into())));
        fs::write(&file, &good[..good.len() - 20]).unwrap();
        assert_eq!(
            lab.rehearse(&saved),
            Err(BackupError::Damaged(name.into())),
            "abgeschnitten"
        );
        fs::remove_file(&file).unwrap();
        assert_eq!(
            lab.rehearse(&saved),
            Err(BackupError::Damaged(name.into())),
            "fehlt"
        );
        fs::write(&file, good).unwrap();
    }

    // Vom Verzeichnis gibt es eine Kopie.
    flip(&lab.sealed().join("verzeichnis.age"));
    assert_eq!(lab.rehearse(&saved), Ok(1000));
    flip(&lab.sealed().join("verzeichnis-kopie.age"));
    assert!(matches!(lab.rehearse(&saved), Err(BackupError::Damaged(_))));
    assert!(matches!(
        lab.try_back_up(2000),
        Err(BackupError::Damaged(_))
    ));

    // Beiseitegelegt ist Platz für eine neue, die vollständig ist.
    let kept = set_aside(&saved.dir, 2000).unwrap();
    assert!(kept.is_dir());
    assert!(lab.back_up(2000));
    assert_eq!(lab.rehearse(&lab.saved()), Ok(2000));
}

#[test]
fn eine_beschaedigte_offene_sicherung_faellt_bei_der_probe_auf() {
    let lab = Lab::new();
    lab.back_up_open(1000);
    lab.write("geheimplan.txt", "zweite Fassung\n");
    lab.commit("feat: zwei");
    lab.back_up_open(2000);
    let saved = saved_projects(&lab.folder()).unwrap().remove(0);
    assert_eq!((saved.encrypted, saved.damaged), (false, false));
    assert_eq!(lab.rehearse(&saved), Ok(2000));

    // Ein Fehler in einem alten Stand, den das Zurückspielen des neuesten nicht berührt.
    let blob = git(&lab.project(), &["rev-parse", "HEAD~:geheimplan.txt"]);
    let loose = saved.dir.join("objects").join(&blob[..2]).join(&blob[2..]);
    if loose.exists() {
        flip(&loose);
    } else {
        let pack = everything(&saved.dir.join("objects/pack"));
        flip(
            &pack
                .iter()
                .find(|(p, _)| p.extension().is_some_and(|e| e == "pack"))
                .unwrap()
                .0,
        );
    }
    assert!(matches!(lab.rehearse(&saved), Err(BackupError::Damaged(_))));

    set_aside(&saved.dir, 3000).unwrap();
    lab.back_up_open(3000);
    let list = saved_projects(&lab.folder()).unwrap();
    assert_eq!(list.iter().filter(|p| p.damaged).count(), 1);
    assert_eq!(
        lab.rehearse(list.iter().find(|p| !p.damaged).unwrap()),
        Ok(3000)
    );
}

#[test]
fn ein_abgezogenes_laufwerk_gilt_nicht_als_beschaedigt() {
    let lab = Lab::new();
    lab.back_up(1000);
    let sealed = lab.saved();
    fs::rename(lab.folder(), lab.at("weg")).unwrap();
    assert!(matches!(
        lab.rehearse(&sealed),
        Err(BackupError::FolderMissing(_))
    ));
    assert!(matches!(
        lab.try_back_up(2000),
        Err(BackupError::FolderMissing(_))
    ));
}

#[test]
fn alte_offene_sicherungen_werden_mitverschluesselt_und_bleiben_lesbar() {
    let lab = Lab::new();
    lab.back_up_open(1000);
    lab.write("geheimplan.txt", "zweite Fassung\n");
    lab.commit("feat: zwei");
    lab.back_up_open(2000);
    let dirs = AppDirs {
        config: lab.at("config"),
        data: lab.at("data"),
    };
    fs::create_dir_all(&dirs.config).unwrap();
    fs::write(dirs.config.join("budget.json"), "{\"a\":1}").unwrap();
    let data = AppData::collect(&dirs, false, "0.1.4", 1).unwrap();
    save_daily(&lab.folder(), &data, "2026-12-30", None).unwrap();
    assert_eq!(unsealed(&lab.folder()), 2);

    let out = seal_folder(&lab.folder(), &lab.key, &lab.work()).unwrap();
    assert_eq!((out.done, out.failed), (2, vec![]));
    assert_eq!(unsealed(&lab.folder()), 0);
    assert!(!project_dir(&lab.folder(), &lab.project()).exists());
    assert_eq!(
        read(lab.restore(1000, "alt").join("geheimplan.txt")),
        "streng geheimer Inhalt\n"
    );

    // Danach geht es nahtlos weiter, und auch die App-Daten sind zu.
    assert!(!lab.back_up(3000), "derselbe Stand");
    lab.write("neu.txt", "drei\n");
    assert!(lab.back_up(4000));
    assert_eq!(lab.saved().stands.len(), 3);
    assert_eq!(lab.rehearse(&lab.saved()), Ok(4000));
    save_daily(&lab.folder(), &data, "2026-12-31", Some(&lab.key)).unwrap();
    let days = everything(&lab.folder().join(DAILY_FOLDER));
    assert_eq!(
        days.len(),
        1,
        "Unverändertes wird nicht noch einmal gespeichert"
    );
    assert_eq!(open_text(&days[0].1, &[]), Err(BackupError::Locked));
    let text = open_text(&days[0].1, std::slice::from_ref(&lab.key)).unwrap();
    assert_eq!(AppData::parse(&text).unwrap(), data);
}

#[test]
fn eine_beschaedigte_offene_sicherung_wird_nicht_geloescht() {
    let lab = Lab::new();
    lab.back_up_open(1000);
    let dir = project_dir(&lab.folder(), &lab.project());
    for (path, _) in everything(&dir.join("objects")) {
        if !path.extension().is_some_and(|e| e == "idx" || e == "rev") {
            flip(&path);
        }
    }
    let out = seal_folder(&lab.folder(), &lab.key, &lab.work()).unwrap();
    assert_eq!((out.done, out.failed.len()), (0, 1));
    assert!(dir.is_dir());
    assert_eq!(unsealed(&lab.folder()), 1);
}

#[test]
fn ohne_schutz_geht_es_offen_weiter_und_beides_bleibt_lesbar() {
    let lab = Lab::new();
    lab.back_up(1000);
    lab.back_up_open(2000);
    let open = project_dir(&lab.folder(), &lab.project());
    assert_eq!(stands(&open).unwrap().len(), 1);
    let dest = lab.at("offen");
    restore(&open, 2000, &dest).unwrap();
    assert_eq!(
        read(dest.join("geheimplan.txt")),
        read(lab.restore(1000, "zu").join("geheimplan.txt"))
    );
}

#[test]
fn viele_staende_werden_ausgeduennt_und_zusammengefasst() {
    let lab = Lab::new();
    // Stündlich, damit schnell viele wegfallen.
    for i in 0..45 {
        lab.write("zahl.txt", format!("{i}\n"));
        assert!(lab.back_up(100 * DAY + i * 60));
    }
    let saved = lab.saved();
    assert!(saved.stands.len() <= 12, "{}", saved.stands.len());
    let packs = everything(&lab.sealed())
        .iter()
        .filter(|(p, _)| p.to_string_lossy().ends_with(".pack.age"))
        .count();
    assert!(packs < 20, "{packs} Teile");
    let last = saved.stands[0].time;
    let oldest = saved.stands.last().unwrap().time;
    assert_eq!(read(lab.restore(last, "neu").join("zahl.txt")), "44\n");
    assert!(lab.restore(oldest, "alt").join("zahl.txt").exists());
    assert_eq!(lab.rehearse(&saved), Ok(last));
}

#[test]
fn flacher_klon_leeres_projekt_und_losgeloester_head() {
    let lab = Lab::new();
    lab.write("b.txt", "b\n");
    lab.commit("feat: b");
    let origin = lab.at("herkunft");
    fs::rename(lab.project(), &origin).unwrap();
    let url = format!("file://{}", origin.display())
        .replace('\\', "/")
        .replace("file://C:", "file:///C:");
    git(
        lab.dir.path(),
        &["clone", "-q", "--depth", "1", &url, "projekt"],
    );
    git(&lab.project(), &["checkout", "-q", "--detach"]);
    assert!(lab.back_up(1000));
    let back = lab.restore(1000, "flach");
    assert_eq!(git(&back, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(git(&back, &["branch", "--show-current"]), "");
    assert_eq!(lab.rehearse(&lab.saved()), Ok(1000));

    fs::remove_dir_all(lab.project()).unwrap();
    fs::create_dir(lab.project()).unwrap();
    git(&lab.project(), &["init", "-q", "-b", "main"]);
    assert!(lab.back_up(2000));
    assert_eq!(lab.rehearse(&lab.saved()), Ok(2000));
}

#[test]
fn die_probe_versteht_zeilenenden_loeschungen_und_ignoriertes() {
    let lab = Lab::new();
    lab.write(".gitattributes", "* text=auto eol=crlf\n");
    lab.write("zeilen.txt", "eins\r\nzwei\r\n");
    lab.write("weg.txt", "weg\n");
    lab.write("log/alt.log", "alt\n");
    lab.commit("feat: mehr");
    lab.write(".gitignore", "log/\n");
    fs::remove_file(lab.project().join("weg.txt")).unwrap();
    lab.write("log/alt.log", "geändert\n");
    lab.back_up(1000);
    lab.back_up_open(1000);
    assert_eq!(lab.rehearse(&lab.saved()), Ok(1000));
    assert_eq!(
        lab.rehearse(&saved_projects(&lab.folder()).unwrap()[0]),
        Ok(1000)
    );
    assert!(!lab.restore(1000, "neu").join("weg.txt").exists());
}

#[test]
fn eintraege_eines_produkts_kommen_nur_geschuetzt_mit() {
    let lab = Lab::new();
    lab.write(".gitignore", "data/\n");
    lab.write(".devwerft/project.json", r#"{"starter":"web-data"}"#);
    lab.write("server/main.js", "\n");
    lab.commit("feat: Daten");
    fs::create_dir(lab.project().join("data")).unwrap();
    let base = rusqlite::Connection::open(lab.project().join("data/app.sqlite")).unwrap();
    // Noch offen und mit Journal: So sieht ein laufendes Produkt aus.
    base.pragma_update(None, "journal_mode", "wal").unwrap();
    base.execute_batch("create table t(x); insert into t values ('Milch');")
        .unwrap();

    assert!(lab.back_up(1000));
    assert!(
        !lab.back_up(1500),
        "unveränderte Einträge ergeben keinen neuen Stand"
    );
    base.execute_batch("insert into t values ('Brot');")
        .unwrap();
    // Fotos liegen daneben (ADR-0153). Auch ein Foto allein ergibt einen neuen Stand.
    let photo = b"\xff\xd8\r\nBild\n\0".to_vec();
    fs::create_dir(lab.project().join("data/files")).unwrap();
    fs::write(lab.project().join("data/files/foto"), &photo).unwrap();
    assert!(lab.back_up(2000));
    assert!(lab.saved().stands[0].data);
    assert_eq!(lab.rehearse(&lab.saved()), Ok(2000));

    let count = |dir: PathBuf| -> i64 {
        rusqlite::Connection::open(dir.join("data/app.sqlite"))
            .unwrap()
            .query_row("select count(*) from t", [], |row| row.get(0))
            .unwrap()
    };
    let back = lab.restore(1000, "eins");
    assert_eq!(count(back.clone()), 1);
    assert_eq!(git(&back, &["status", "--porcelain"]), "");
    assert!(!back.join("data/files").exists());
    let back = lab.restore(2000, "zwei");
    assert_eq!(count(back.clone()), 2);
    assert_eq!(fs::read(back.join("data/files/foto")).unwrap(), photo);

    lab.back_up_open(3000);
    let open = saved_projects(&lab.folder()).unwrap().remove(0);
    assert!(!open.stands[0].data);
}

/// Unter Windows wandelt Git Zeilenenden meist um. Dafür laufen die Tests noch
/// einmal mit dieser Einstellung, in einem eigenen Prozess.
#[test]
fn zurueckgeholtes_gilt_auch_mit_umgewandelten_zeilenenden_als_unveraendert() {
    let lab = tempfile::tempdir().unwrap();
    let config = lab.path().join("gitconfig");
    fs::write(
        &config,
        "[core]\n\tautocrlf = true\n[filter \"langsam\"]\n\tsmudge = sleep 2 && cat\n",
    )
    .unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "--include-ignored",
            "staende_kommen_mit_branches_und_loser_arbeit_zurueck",
            "eintraege_eines_produkts_kommen_nur_geschuetzt_mit",
            "windows_zeilenenden_gelten_nicht_als_aenderung",
            "zeilenenden_bleiben_auch_wenn_das_zurueckholen_dauert",
        ])
        .env("GIT_CONFIG_GLOBAL", &config)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("4 passed"), "{text}");
}

#[test]
#[ignore = "läuft im Test darüber mit core.autocrlf=true"]
fn windows_zeilenenden_gelten_nicht_als_aenderung() {
    let lab = Lab::new();
    let status = |dir: &Path| {
        let args = ["-c", "core.autocrlf=true", "status", "--porcelain"];
        git(dir, &args)
    };
    // Im Commit steht LF, im Ordner CRLF, so wie Git unter Windows auscheckt.
    lab.write("geheimplan.txt", "streng geheimer Inhalt\r\n");
    git(&lab.project(), &["-c", "core.autocrlf=true", "add", "-A"]);
    assert_eq!(status(&lab.project()), "");
    lab.back_up(1000);
    lab.back_up_open(1000);
    let open = lab.at("offen");
    restore(&project_dir(&lab.folder(), &lab.project()), 1000, &open).unwrap();
    for back in [lab.restore(1000, "geschuetzt"), open] {
        assert_eq!(
            read(back.join("geheimplan.txt")),
            "streng geheimer Inhalt\r\n"
        );
        assert_eq!(status(&back), "");
    }
}

#[test]
#[ignore = "läuft in einem Test weiter oben mit core.autocrlf=true"]
fn zeilenenden_bleiben_auch_wenn_das_zurueckholen_dauert() {
    let lab = Lab::new();
    // Die Datei mit LF liegt beim Auschecken schon eine Weile da, bis der Index
    // geschrieben ist. Git hält sie dann für unverändert, ohne hineinzusehen.
    lab.write(".gitattributes", "z.txt filter=langsam\n");
    lab.write("a.txt", "eins\n");
    lab.write("z.txt", "zuletzt\n");
    lab.commit("drei Dateien");
    lab.back_up(1000);
    let back = lab.restore(1000, "neu");
    assert_eq!(read(back.join("a.txt")), "eins\n");
}

#[test]
fn probe_erkennt_unlesbare_stand_beschreibung() {
    let lab = Lab::new();
    lab.back_up_open(1000);
    let saved = saved_projects(&lab.folder()).unwrap().remove(0);
    let tree = git(
        &saved.dir,
        &["rev-parse", "refs/devwerft/1000/stand^{tree}"],
    );
    let bad_commit = git(&saved.dir, &["commit-tree", &tree, "-m", "{kaputt"]);
    git(
        &saved.dir,
        &["update-ref", "refs/devwerft/2000/stand", &bad_commit],
    );
    assert!(matches!(lab.rehearse(&saved), Err(BackupError::Damaged(_))));
}
