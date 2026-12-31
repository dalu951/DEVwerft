//! Arbeitskopien, die sofort startklar sind (ADR-0076).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use devwerft_core::copies::{Copies, CopyError, CopySettings, SetupRun, SkipReason};
use devwerft_core::git::{MergeOutcome, Repo};
use devwerft_core::trust::Trust;
use tempfile::TempDir;

#[path = "common/lines.rs"]
mod lines;
use lines::text;

struct Place {
    _dir: TempDir,
    root: PathBuf,
    repo: Repo,
    copies: Copies,
    base: PathBuf,
}

fn write(dir: &Path, name: &str, content: &str) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn commit(path: &Path, files: &[&str], message: &str) {
    let repo = Repo::open(path).unwrap();
    repo.stage(files).unwrap();
    repo.commit(message).unwrap();
}

/// Web-App mit Geheimdatei, die nicht einmal in `.gitignore` steht.
fn place() -> Place {
    let dir = TempDir::new().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let root = base.join("home/app");
    fs::create_dir_all(&root).unwrap();
    let raw = git2::Repository::init(&root).unwrap();
    raw.set_head("refs/heads/main").unwrap();
    let repo = Repo::open(&root).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    write(&root, "README.md", "Hallo\n");
    write(&root, ".env.example", "KEY=hier eintragen\n");
    write(&root, ".gitignore", "node_modules/\n");
    commit(
        &root,
        &["README.md", ".env.example", ".gitignore"],
        "docs: Anfang",
    );
    write(&root, ".env", "KEY=streng-geheim\n");
    let copies = Copies::new(
        base.join("config/arbeitskopien.json"),
        base.join("home"),
        base.join("data/arbeitskopien"),
    );
    Place {
        _dir: dir,
        root,
        repo,
        copies,
        base,
    }
}

impl Place {
    fn save(&self, setup: &str, carry: &[&str]) -> Result<CopySettings, CopyError> {
        self.copies.save(&self.repo, &settings(setup, carry))
    }

    fn create(&self, task: &str) -> devwerft_core::copies::Created {
        self.copies
            .create(&self.repo, task, "claude", None)
            .unwrap()
    }

    fn set_up(&self, name: &str) -> devwerft_core::copies::SetupReport {
        self.copies
            .set_up(&self.repo, name, &run(&AtomicBool::new(false)))
            .unwrap()
    }
}

fn settings(setup: &str, carry: &[&str]) -> CopySettings {
    CopySettings {
        setup: setup.into(),
        carry: carry.iter().map(|c| c.to_string()).collect(),
        place: None,
    }
}

fn run(cancel: &AtomicBool) -> SetupRun<'_> {
    SetupRun {
        limit: Duration::from_secs(60),
        cancel,
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn nimmt_dateien_mit_und_vergibt_eigene_ports() {
    let p = place();
    p.save("", &[".env"]).unwrap();
    let a = p.create("Suche");
    let b = p.create("Export");
    assert_eq!(
        text(a.copy.worktree.path.join(".env")),
        "KEY=streng-geheim\n"
    );
    assert!(a.skipped.is_empty() && !a.copy.needs_setup);
    let (first, second) = (a.copy.port.unwrap(), b.copy.port.unwrap());
    assert!(first.abs_diff(second) >= 10, "{first} {second}");
    // Weder im Projekt noch in den Arbeitskopien sieht Git die Datei.
    assert!(p.repo.status().unwrap().is_empty());
    assert!(
        p.copies
            .list(&p.repo)
            .unwrap()
            .iter()
            .all(|c| c.worktree.changes.is_empty())
    );

    let note = p.copies.note(&a.copy.worktree.path).unwrap();
    assert!(note.contains(&first.to_string()) && note.contains(".env"));
    assert_eq!(p.copies.port(&a.copy.worktree.path), Some(first));
    // Der Projektordner selbst ist keine Arbeitskopie.
    assert_eq!(p.copies.note(&p.root), None);

    // Verworfen: Port und Ausnahme in Git sind wieder frei.
    p.copies
        .remove(&p.repo, &a.copy.worktree.name, None)
        .unwrap();
    assert_eq!(p.create("Dritte").copy.port, Some(first));
}

#[test]
fn ohne_einstellung_bleibt_alles_wie_bisher() {
    let p = place();
    assert_eq!(p.copies.settings(&p.repo).unwrap(), None);
    let made = p.create("Suche");
    assert!(!made.copy.worktree.path.join(".env").exists());
    assert!(!made.copy.needs_setup);
}

#[test]
fn schlaegt_befehl_und_dateien_vor() {
    let p = place();
    write(&p.root, "package.json", "{}");
    write(&p.root, "package-lock.json", "{}");
    write(&p.root, "web/pnpm-lock.yaml", "");
    write(&p.root, "web/package.json", "{}");
    write(&p.root, "web/.env.local", "A=1\n");
    write(&p.root, "node_modules/x/.env", "B=1\n");
    let found = p.copies.suggest(&p.repo).unwrap();
    assert_eq!(
        found.setup,
        "npm ci\npnpm --dir web install --frozen-lockfile"
    );
    assert_eq!(found.carry, [".env", "web/.env.local"]);
    p.save(&found.setup, &[".env", "web/.env.local"]).unwrap();
}

#[test]
fn lehnt_ungeeignete_einstellungen_ab() {
    let p = place();
    fs::create_dir_all(p.root.join("ordner")).unwrap();
    write(&p.base, "draussen.txt", "x");
    let error = |carry: &str| p.save("", &[carry]).unwrap_err();
    assert!(matches!(error("README.md"), CopyError::Tracked(_)));
    assert!(matches!(error("fehlt"), CopyError::FileMissing(_)));
    assert!(matches!(error("ordner"), CopyError::NotAFile(_)));
    assert!(matches!(
        error("../../draussen.txt"),
        CopyError::NotAFile(_)
    ));
    assert!(matches!(error(".git/config"), CopyError::NotAFile(_)));
    assert!(matches!(
        p.save("npm ci && npm run build", &[]).unwrap_err(),
        CopyError::Shell(_)
    ));

    let at = |place: &Path| {
        let wanted = CopySettings {
            place: Some(place.to_path_buf()),
            ..CopySettings::default()
        };
        p.copies.save(&p.repo, &wanted)
    };
    fs::create_dir_all(p.base.join("home/.ssh")).unwrap();
    fs::create_dir_all(p.base.join("home/kopien")).unwrap();
    assert!(matches!(at(&p.root), Err(CopyError::PlaceInRepo(_))));
    assert!(matches!(
        at(&p.base.join("home")),
        Err(CopyError::PlaceTooBroad(_))
    ));
    assert!(matches!(
        at(&p.base.join("home/.ssh")),
        Err(CopyError::PlaceSecret(_))
    ));
    assert!(matches!(
        at(&p.base.join("nirgends")),
        Err(CopyError::PlaceMissing(_))
    ));
    // Nichts davon wurde gespeichert.
    assert_eq!(p.copies.settings(&p.repo).unwrap(), None);

    at(&p.base.join("home/kopien")).unwrap();
    let made = p.create("Suche");
    assert!(
        made.copy
            .worktree
            .path
            .starts_with(p.base.join("home/kopien"))
    );
    // Ist der Ordner weg, entsteht nichts an anderer Stelle.
    p.copies.remove(&p.repo, "suche", None).unwrap();
    fs::remove_dir_all(p.base.join("home/kopien")).unwrap();
    assert!(matches!(
        p.copies.create(&p.repo, "Neu", "claude", None),
        Err(CopyError::PlaceMissing(_))
    ));
}

#[test]
fn startet_beim_gewaehlten_branch() {
    let p = place();
    p.repo.create_branch("thema", true).unwrap();
    write(&p.root, "thema.txt", "thema\n");
    commit(&p.root, &["thema.txt"], "feat: Thema");
    p.repo.switch_branch("main").unwrap();

    let made = p
        .copies
        .create(&p.repo, "Mehr", "claude", Some("thema"))
        .unwrap();
    let path = made.copy.worktree.path;
    assert_eq!(made.copy.worktree.base.as_deref(), Some("thema"));
    assert!(path.join("thema.txt").exists());
    write(&path, "mehr.txt", "mehr\n");

    // Im Projekt ist noch main aktiv: „thema“ käme sonst ungefragt mit.
    let err = p.copies.merge(&p.repo, "mehr", "feat: Mehr").unwrap_err();
    assert!(
        err.to_string().contains("Wechsle dort zuerst auf „thema“"),
        "{err}"
    );
    assert!(!p.root.join("mehr.txt").exists());
    p.repo.switch_branch("thema").unwrap();
    assert!(matches!(
        p.copies.merge(&p.repo, "mehr", "feat: Mehr").unwrap(),
        MergeOutcome::Merged { .. }
    ));
    assert!(p.root.join("mehr.txt").exists());
    assert!(
        p.copies
            .create(&p.repo, "X", "claude", Some("gibtsnicht"))
            .is_err()
    );
}

#[test]
fn startet_bei_einem_branch_vom_server() {
    let p = place();
    p.repo.create_branch("thema", true).unwrap();
    write(&p.root, "thema.txt", "thema\n");
    commit(&p.root, &["thema.txt"], "feat: Thema");
    p.repo.switch_branch("main").unwrap();
    let url = p.root.display().to_string();
    git(&p.root, &["clone", "--quiet", &url, "../klon"]);
    let klon = Repo::open(&p.base.join("home/klon")).unwrap();
    klon.set_identity("Test Person", "test@example.com")
        .unwrap();

    assert_eq!(klon.start_points().unwrap(), ["main", "origin/thema"]);

    let made = p
        .copies
        .create(&klon, "Mehr", "claude", Some("origin/thema"))
        .unwrap();
    assert_eq!(made.copy.worktree.base.as_deref(), Some("thema"));
    assert_eq!(
        (made.copy.worktree.ahead, made.copy.worktree.behind),
        (0, 0)
    );
    write(&made.copy.worktree.path, "a.txt", "a\n");
    commit(&made.copy.worktree.path, &["a.txt"], "feat: a");
    assert_eq!(klon.worktree("mehr").unwrap().ahead, 1);
    // Branches anderer Agenten stehen nicht zur Wahl.
    assert_eq!(klon.start_points().unwrap(), ["main", "origin/thema"]);
}

#[test]
fn geheimdateien_kommen_beim_sichern_nicht_mit() {
    let p = place();
    p.save("", &[".env"]).unwrap();
    let path = p.create("Suche").copy.worktree.path;
    write(&path, "suche.txt", "suche\n");
    // Der Agent erzwingt es und legt eine Kopie an, committet aber nicht selbst.
    git(&path, &["add", "--force", ".env"]);
    fs::copy(path.join(".env"), path.join("env.bak")).unwrap();
    match p.copies.merge(&p.repo, "suche", "feat: Suche").unwrap() {
        MergeOutcome::Merged { files, .. } => assert_eq!(files, ["suche.txt"]),
        other => panic!("{other:?}"),
    }
    assert!(!git(&p.root, &["log", "--all", "--name-only"]).contains("env.bak"));
    assert_eq!(text(p.root.join(".env")), "KEY=streng-geheim\n");
}

#[test]
fn committete_geheimdateien_halten_das_uebernehmen_auf() {
    let p = place();
    p.save("", &[".env"]).unwrap();
    let path = p.create("Suche").copy.worktree.path;
    let before = git(&p.root, &["rev-parse", "HEAD"]);
    write(&path, "suche.txt", "suche\n");
    // Gleicher Inhalt wie eine Vorlage im Projekt ist kein Geheimnis.
    fs::copy(path.join(".env.example"), path.join("vorlage.txt")).unwrap();
    fs::copy(path.join(".env"), path.join("kopie.txt")).unwrap();
    git(&path, &["add", "--force", "--all", ".", ".env"]);
    git(&path, &["commit", "--quiet", "-m", "feat: alles"]);
    // Auch wenn ein späterer Commit sie wieder entfernt, stünde sie im Verlauf.
    git(&path, &["rm", "--quiet", "--cached", ".env"]);
    git(&path, &["commit", "--quiet", "-m", "fix: Hoppla"]);

    let secrets = MergeOutcome::Secrets {
        files: vec![".env".into(), "kopie.txt".into()],
    };
    assert_eq!(
        p.copies.merge(&p.repo, "suche", "feat: Suche").unwrap(),
        secrets
    );
    assert_eq!(git(&p.root, &["rev-parse", "HEAD"]), before);

    p.copies.purge(&p.repo, "suche", "feat: Suche").unwrap();
    assert!(path.join(".env").exists(), "die Datei selbst bleibt");
    match p.copies.merge(&p.repo, "suche", "feat: Suche").unwrap() {
        MergeOutcome::Merged { files, .. } => assert_eq!(files, ["suche.txt", "vorlage.txt"]),
        other => panic!("{other:?}"),
    }
    let log = git(&p.root, &["log", "--all", "--name-only", "--format=%s"]);
    assert!(
        !log.contains("kopie.txt") && !log.contains("\n.env\n"),
        "{log}"
    );
}

#[test]
fn behaltener_branch_enthaelt_die_arbeit_ohne_geheimnisse() {
    let p = place();
    p.save("", &[".env"]).unwrap();
    let path = p.create("Suche").copy.worktree.path;
    git(&path, &["add", "--force", ".env"]);
    git(&path, &["commit", "--quiet", "-m", "feat: alles"]);
    write(&path, "offen.txt", "offen\n");
    p.copies
        .remove(&p.repo, "suche", Some("feat: Suche"))
        .unwrap();
    assert!(!path.exists());
    let log = git(
        &p.root,
        &["log", "--name-only", "--format=", "main..devwerft/suche"],
    );
    assert_eq!(log.trim(), "offen.txt");
}

#[test]
fn scheitert_das_herausnehmen_bleibt_alles_wie_zuvor() {
    let p = place();
    p.save("", &[".env"]).unwrap();
    let path = p.create("Suche").copy.worktree.path;
    write(&path, "suche.txt", "suche\n");
    git(&path, &["add", "--force", ".env", "suche.txt"]);
    git(&path, &["commit", "--quiet", "-m", "feat: alles"]);
    let tip = git(&path, &["rev-parse", "HEAD"]);
    // Eine leere Nachricht lehnt Git ab.
    assert!(p.copies.purge(&p.repo, "suche", " ").is_err());
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), tip);
    assert!(p.repo.worktree("suche").unwrap().changes.is_empty());
}

#[test]
fn fehlende_und_mitgebrachte_dateien_werden_gemeldet() {
    let p = place();
    write(&p.root, "alt.env", "x\n");
    p.save("", &[".env", "alt.env"]).unwrap();
    fs::remove_file(p.root.join("alt.env")).unwrap();
    p.repo.create_branch("mit", true).unwrap();
    git(&p.root, &["add", "--force", ".env"]);
    git(&p.root, &["commit", "--quiet", "-m", "chore: env"]);
    write(&p.root, ".env", "KEY=nur lokal\n");
    let made = p.create("Suche");
    let reasons: Vec<_> = made
        .skipped
        .iter()
        .map(|s| (s.path.as_str(), s.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            (".env", SkipReason::Tracked),
            ("alt.env", SkipReason::Missing)
        ]
    );
    assert_eq!(
        text(made.copy.worktree.path.join(".env")),
        "KEY=streng-geheim\n"
    );
}

#[cfg(unix)]
#[test]
fn verweise_fuehren_nicht_aus_der_arbeitskopie() {
    let p = place();
    let outside = p.base.join("fremd");
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, p.root.join("config")).unwrap();
    commit(&p.root, &["config"], "feat: Verweis");
    // Im Projektordner ist `config` gerade ein echter Ordner mit Einstellungen.
    fs::remove_file(p.root.join("config")).unwrap();
    write(&p.root, "config/lokal.env", "x\n");
    write(&p.base, "geheim.txt", "x");
    std::os::unix::fs::symlink(p.base.join("geheim.txt"), p.root.join("verweis")).unwrap();
    assert!(matches!(
        p.save("", &["verweis"]),
        Err(CopyError::NotAFile(_))
    ));
    p.save("", &["config/lokal.env"]).unwrap();
    let made = p.create("Suche");
    assert_eq!(made.skipped[0].reason, SkipReason::Unsafe);
    assert!(!outside.join("lokal.env").exists());
}

#[test]
fn einrichtung_laeuft_in_der_arbeitskopie_mit_eigenem_port() {
    let p = place();
    write(
        &p.root,
        "setup.js",
        "const fs = require('fs');\n\
         if (!fs.existsSync('.env')) process.exit(3);\n\
         fs.writeFileSync('fertig.txt', process.env.PORT + ' ' + process.argv[2]);\n",
    );
    commit(&p.root, &["setup.js"], "feat: Einrichtung");
    p.save("# zuerst\nnode setup.js 'a b'", &[".env"]).unwrap();
    let made = p.create("Suche");
    assert!(made.copy.needs_setup);
    let report = p.set_up("suche");
    assert!(report.success, "{report:?}");
    let written = text(made.copy.worktree.path.join("fertig.txt"));
    assert_eq!(written, format!("{} a b", made.copy.port.unwrap()));
    assert!(!p.root.join("fertig.txt").exists());
    assert!(!p.copies.list(&p.repo).unwrap()[0].needs_setup);
}

#[test]
fn gescheiterte_einrichtung_sagt_woran_es_lag() {
    let p = place();
    write(
        &p.root,
        "kaputt.js",
        "console.error('Paket fehlt'); process.exit(1);\n",
    );
    commit(&p.root, &["kaputt.js"], "feat: kaputt");
    p.save("node --version\nnode kaputt.js\nnode --version", &[])
        .unwrap();
    p.create("Suche");
    let report = p.set_up("suche");
    assert!(!report.success && !report.cancelled);
    assert_eq!(report.failed.as_deref(), Some("node kaputt.js"));
    assert!(report.output.contains("Paket fehlt"));
    assert!(p.copies.list(&p.repo).unwrap()[0].needs_setup);

    p.save("gibt-es-nicht-xyz los", &[]).unwrap();
    let report = p.set_up("suche");
    assert!(report.output.contains("nicht installiert"), "{report:?}");

    p.save("node -e 'setTimeout(()=>{},60000)'", &[]).unwrap();
    let report = p
        .copies
        .set_up(&p.repo, "suche", &run(&AtomicBool::new(true)))
        .unwrap();
    assert!(report.cancelled);
    let hurry = AtomicBool::new(false);
    let short = SetupRun {
        limit: Duration::from_millis(200),
        cancel: &hurry,
    };
    assert!(p.copies.set_up(&p.repo, "suche", &short).unwrap().timed_out);
}

#[test]
fn zeigt_platz_und_gibt_ihn_frei() {
    let p = place();
    p.save("node --version", &[".env"]).unwrap();
    let path = p.create("Suche").copy.worktree.path;
    p.set_up("suche");
    write(&path, "node_modules/x/gross.js", &"x".repeat(300_000));
    write(
        &path,
        "build/bleibt.txt",
        "nicht ausgeschlossen, also Arbeit\n",
    );
    let space = &p.copies.space(&p.repo).unwrap()[0];
    assert!(space.rebuildable >= 300_000, "{space:?}");
    assert!(space.total > space.rebuildable && space.total < 2 * space.rebuildable);

    p.copies.slim(&p.repo, "suche").unwrap();
    assert!(!path.join("node_modules").exists());
    assert!(path.join("build/bleibt.txt").exists() && path.join(".env").exists());
    assert_eq!(p.copies.space(&p.repo).unwrap()[0].rebuildable, 0);
    assert!(p.copies.list(&p.repo).unwrap()[0].needs_setup);
}

/// Eine Kopie mit Paketen, wie `npm install` und Python sie anlegen.
fn supplied(p: &Place, task: &str) -> PathBuf {
    write(
        &p.root,
        ".gitignore",
        "node_modules/\n.venv/\ndist/\ntarget/\n",
    );
    write(&p.root, "package.json", "{}\n");
    commit(&p.root, &[".gitignore", "package.json"], "chore: Pakete");
    p.save("node --version", &[".env"]).unwrap();
    let path = p.create(task).copy.worktree.path;
    write(&path, "node_modules/x/gross.js", &"x".repeat(300_000));
    write(&path, "dist/von-hand.txt", "nur hier\n");
    // Ohne Liste der Pakete ließe sich das nicht wiederherstellen.
    write(&path, ".venv/pyvenv.cfg", "home = /usr\n");
    write(&path, "README.md", "noch nicht gesichert\n");
    path
}

fn later(days: u64) -> SystemTime {
    SystemTime::now() + Duration::from_secs(days * 24 * 60 * 60)
}

#[test]
fn raeumt_nur_wiederherstellbares_aus_ruhenden_kopien() {
    let p = place();
    let path = supplied(&p, "Suche");
    let name = "suche";
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    assert_eq!(p.copies.tidy(&p.repo, name, hour_ago).unwrap(), 0);
    assert!(path.join("node_modules").exists(), "eben erst benutzt");

    let port = p.copies.port(&path).unwrap();
    let server = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    assert_eq!(p.copies.tidy(&p.repo, name, later(1)).unwrap(), 0);
    assert!(path.join("node_modules").exists(), "dort läuft ein Server");
    drop(server);

    assert!(p.copies.tidy(&p.repo, name, later(1)).unwrap() >= 300_000);
    assert!(!path.join("node_modules").exists());
    assert_eq!(text(path.join("README.md")), "noch nicht gesichert\n");
    assert!(path.join("dist/von-hand.txt").exists());
    assert!(path.join(".venv/pyvenv.cfg").exists());
    assert_eq!(p.copies.tidy(&p.repo, name, later(1)).unwrap(), 0);
    // Neben der Kopie bleibt nichts liegen.
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(
        p.copies.projects().into_iter().collect::<Vec<_>>(),
        [&*p.root]
    );
}

#[test]
fn eine_geaenderte_datei_haelt_die_pakete() {
    let p = place();
    let path = supplied(&p, "Suche");
    // Alles andere ist älter als die Grenze, nur diese Datei nicht.
    write(&path, "src/neu.js", "1\n");
    let file = fs::File::options()
        .write(true)
        .open(path.join("src/neu.js"))
        .unwrap();
    file.set_modified(later(3)).unwrap();
    drop(file);
    assert_eq!(p.copies.tidy(&p.repo, "suche", later(1)).unwrap(), 0);
    assert!(path.join("node_modules").exists());
}

#[test]
fn versioniertes_und_fremde_kopien_bleiben() {
    let p = place();
    let path = supplied(&p, "Suche");
    git(&path, &["add", "-f", "node_modules/x/gross.js"]);
    assert_eq!(p.copies.tidy(&p.repo, "suche", later(1)).unwrap(), 0);
    p.copies.slim(&p.repo, "suche").unwrap();
    assert!(path.join("node_modules/x/gross.js").exists());
    git(&path, &["reset", "-q", "node_modules/x/gross.js"]);

    // Steht die Kopie nicht im Verzeichnis, hat sie jemand anders angelegt.
    fs::remove_file(p.base.join("config/arbeitskopien.json")).unwrap();
    assert_eq!(p.copies.tidy(&p.repo, "suche", later(1)).unwrap(), 0);
    assert!(path.join("node_modules").exists());
}

#[cfg(unix)]
#[test]
fn folgt_keinem_verweis_aus_der_kopie() {
    let p = place();
    let path = supplied(&p, "Suche");
    let strange = p.base.join("fremd");
    write(&strange, "node_modules/brief.txt", &"x".repeat(300_000));
    write(&strange, "package.json", "{}");
    write(&strange, ".gitignore", "*\n");
    fs::remove_dir_all(path.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(strange.join("node_modules"), path.join("node_modules")).unwrap();
    std::os::unix::fs::symlink(&strange, path.join("hinaus")).unwrap();
    assert!(p.copies.space(&p.repo).unwrap()[0].total < 200_000);
    assert_eq!(p.copies.tidy(&p.repo, "suche", later(1)).unwrap(), 0);
    p.copies.slim(&p.repo, "suche").unwrap();
    assert!(strange.join("node_modules/brief.txt").exists());
}

#[test]
fn skripte_der_einrichtung_brauchen_eine_freigabe() {
    let p = place();
    write(&p.root, "scripts/setup.js", "1\n");
    commit(&p.root, &["scripts/setup.js"], "feat: Einrichtung");
    p.save("node scripts/setup.js", &[]).unwrap();
    let path = p.create("Suche").copy.worktree.path;
    let trust = Trust::new(p.base.join("config/trust.json"), p.base.join("home"))
        .with_copies(p.base.join("config/arbeitskopien.json"));
    let report = trust.report(&path);
    assert_eq!(report.open.len(), 1);
    assert_eq!(report.open[0].part.path, "scripts/setup.js");
    // Im Projekt selbst läuft die Einrichtung nie.
    assert!(trust.check(&p.root).is_ok());
    let seen = [devwerft_core::trust::Seen {
        path: "scripts/setup.js".into(),
        hash: report.open[0].part.hash.clone(),
    }];
    trust.approve(&path, &seen).unwrap();
    // Die Freigabe gilt auch in der nächsten Arbeitskopie, bis sich etwas ändert.
    let next = p.create("Export").copy.worktree.path;
    assert!(trust.check(&next).is_ok());
    write(&next, "scripts/setup.js", "2\n");
    assert!(trust.check(&next).is_err());
}

/// Der Agent beginnt mit dem Zusammenführen und hört mitten im Konflikt auf.
#[test]
fn offener_konflikt_in_der_arbeitskopie_wird_gemeldet() {
    let p = place();
    let copy = p.create("Text ändern").copy.worktree;
    write(&copy.path, "README.md", "Hallo Agent\n");
    commit(&copy.path, &["README.md"], "feat: Agent");
    write(&p.root, "README.md", "Hallo Projekt\n");
    commit(&p.root, &["README.md"], "feat: Projekt");
    let merge = std::process::Command::new("git")
        .current_dir(&copy.path)
        .args(["merge", "main"])
        .output()
        .unwrap();
    assert!(!merge.status.success());

    assert_eq!(p.repo.worktree(&copy.name).unwrap().changes, ["README.md"]);
    let outcome = p.copies.merge(&p.repo, &copy.name, "feat: x").unwrap();
    assert_eq!(
        outcome,
        MergeOutcome::Conflicts {
            files: vec!["README.md".into()]
        }
    );
    // Behalten ginge nur mit den Konfliktzeichen darin.
    let err = p
        .copies
        .remove(&p.repo, &copy.name, Some("feat: x"))
        .unwrap_err();
    assert!(
        err.to_string().contains("noch nicht abgeschlossen"),
        "{err}"
    );
    assert!(copy.path.exists());

    write(&copy.path, "README.md", "Hallo zusammen\n");
    git(&copy.path, &["add", "README.md"]);
    let outcome = p.copies.merge(&p.repo, &copy.name, "feat: x").unwrap();
    assert!(
        matches!(outcome, MergeOutcome::Merged { .. }),
        "{outcome:?}"
    );
    assert_eq!(text(p.root.join("README.md")), "Hallo zusammen\n");
}

#[test]
fn arbeit_auf_eigenem_branch_des_agenten_geht_nicht_verloren() {
    for switch in [
        &["checkout", "-b", "feature/neu"][..],
        &["checkout", "--detach"],
        &["branch", "-m", "umbenannt"],
    ] {
        let p = place();
        let copy = p.create("Neue Seite").copy.worktree;
        git(&copy.path, switch);
        write(&copy.path, "seite.txt", "fertig\n");
        commit(&copy.path, &["seite.txt"], "feat: Seite");
        write(&copy.path, "offen.txt", "noch offen\n");

        let list = p.repo.worktrees().unwrap();
        assert_eq!(list.len(), 1, "{switch:?}");
        assert_eq!(list[0].task, "Neue Seite");
        assert_eq!(
            (list[0].ahead, &list[0].changes[..]),
            (1, &["offen.txt".to_string()][..])
        );

        let outcome = p.copies.merge(&p.repo, &copy.name, "feat: x").unwrap();
        assert!(
            matches!(outcome, MergeOutcome::Merged { .. }),
            "{outcome:?}"
        );
        assert_eq!(text(p.root.join("seite.txt")), "fertig\n");
        assert_eq!(text(p.root.join("offen.txt")), "noch offen\n");
        assert!(p.repo.worktrees().unwrap().is_empty());
        // Einen Branch, den der Agent selbst angelegt hat, löscht die App nicht.
        let kept = git(&p.root, &["branch", "--list", "feature/neu"]);
        assert_eq!(!kept.trim().is_empty(), switch.contains(&"-b"));
    }
}

#[test]
fn behalten_nimmt_arbeit_ohne_branch_mit() {
    let p = place();
    let copy = p.create("Neue Seite").copy.worktree;
    git(&copy.path, &["checkout", "--detach"]);
    write(&copy.path, "seite.txt", "fertig\n");
    commit(&copy.path, &["seite.txt"], "feat: Seite");
    p.copies
        .remove(&p.repo, &copy.name, Some("feat: x"))
        .unwrap();
    let files = git(&p.root, &["ls-tree", "--name-only", &copy.branch]);
    assert!(files.contains("seite.txt"), "{files}");
}

#[test]
fn fremder_stand_in_der_arbeitskopie_wird_nicht_uebernommen() {
    let p = place();
    let copy = p.create("Neue Seite").copy.worktree;
    write(&copy.path, "seite.txt", "fertig\n");
    commit(&copy.path, &["seite.txt"], "feat: Seite");
    git(&copy.path, &["checkout", "-b", "anderes", "HEAD~1"]);
    write(&copy.path, "anderes.txt", "x\n");

    let err = p
        .copies
        .merge(&p.repo, &copy.name, "feat: x")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("anderen Stand") && err.contains(&copy.branch),
        "{err}"
    );
    assert!(copy.path.join("anderes.txt").exists());
    assert_eq!(git(&p.root, &["status", "--porcelain"]).lines().count(), 1);
}

/// Zwei Klicks auf „Übernehmen“ kurz hintereinander.
#[test]
fn gleichzeitiges_uebernehmen_kommt_sich_nicht_in_die_quere() {
    let p = place();
    let names: Vec<String> = (0..4)
        .map(|n| {
            let copy = p.create(&format!("Seite {n}")).copy.worktree;
            write(&copy.path, &format!("seite{n}.txt"), "fertig\n");
            copy.name
        })
        .collect();
    std::thread::scope(|scope| {
        for name in &names {
            let (copies, root) = (&p.copies, &p.root);
            scope.spawn(move || {
                let repo = Repo::open(root).unwrap();
                let outcome = copies.merge(&repo, name, "feat: x").unwrap();
                assert!(
                    matches!(outcome, MergeOutcome::Merged { .. }),
                    "{outcome:?}"
                );
            });
        }
    });
    for n in 0..4 {
        assert!(p.root.join(format!("seite{n}.txt")).exists());
    }
    assert!(p.repo.worktrees().unwrap().is_empty());
}
