//! Stände vor jedem Auftrag und das Zurücksetzen darauf (ADR-0075), mit echtem
//! `git` und ohne Netz.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::checkpoint::{CheckpointError, Checkpoints, Fate};

const S: &str = "sitzung-1";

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
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {err}");
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

struct Lab {
    dir: tempfile::TempDir,
}

impl Lab {
    fn new() -> Self {
        let lab = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(lab.project()).unwrap();
        git(&lab.project(), &["init", "-q", "-b", "main"]);
        lab
    }

    fn with_commit() -> Self {
        let lab = Self::new();
        lab.write("a.txt", "eins\n");
        lab.write("src/b.txt", "zwei\n");
        lab.write(".gitignore", "geheim.env\n/bau/\n");
        lab.commit("feat: start");
        lab
    }

    fn project(&self) -> PathBuf {
        self.dir.path().join("projekt")
    }

    fn points(&self) -> Checkpoints {
        Checkpoints::new(&self.dir.path().join("staende"))
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let file = self.project().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.project().join(path)).unwrap()
    }

    fn remove(&self, path: &str) {
        fs::remove_file(self.project().join(path)).unwrap();
    }

    fn has(&self, path: &str) -> bool {
        fs::symlink_metadata(self.project().join(path)).is_ok()
    }

    fn commit(&self, message: &str) {
        git(&self.project(), &["add", "-A"]);
        git(&self.project(), &["commit", "-q", "-m", message]);
    }

    fn save(&self, now: i64) -> String {
        let made = self.points().create(&self.project(), S, now).unwrap();
        made.expect("Git-Projekt")
    }

    fn back(&self, id: &str, now: i64) -> Result<String, CheckpointError> {
        self.points().restore(&self.project(), S, id, now)
    }

    /// Jede Datei mit Inhalt und Ausführrecht, ohne `.git`.
    fn files(&self) -> BTreeMap<String, (Vec<u8>, bool)> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, (Vec<u8>, bool)>) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if entry.file_name() == ".git" {
                    continue;
                }
                if entry.file_type().unwrap().is_dir() {
                    walk(root, &path, out);
                    continue;
                }
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                let content = match fs::read_link(&path) {
                    Ok(to) => to.to_string_lossy().into_owned().into_bytes(),
                    Err(_) => fs::read(&path).unwrap(),
                };
                out.insert(name.replace('\\', "/"), (content, runs(&path)));
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.project(), &self.project(), &mut out);
        out
    }
}

#[cfg(unix)]
fn runs(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o100 != 0
}

#[cfg(not(unix))]
fn runs(_: &Path) -> bool {
    false
}

#[test]
fn nach_drei_auftraegen_kommt_jeder_stand_genau_zurueck() {
    let lab = Lab::with_commit();
    // Schon vor dem ersten Auftrag liegt Ungesichertes da.
    lab.write("a.txt", "eins, von mir geändert\n");
    lab.write("notiz.txt", "nur hier\n");
    lab.write("bilder/logo.bin", [0u8, 159, 146, 150, 13, 10, 0]);
    let mut stands = vec![(lab.save(100), lab.files())];

    // Auftrag 1: ändern, neu anlegen.
    lab.write("a.txt", "vom Agenten\r\n");
    lab.write("neu/tief/c.txt", "c\n");
    stands.push((lab.save(200), lab.files()));

    // Auftrag 2: löschen, Datei wird Ordner, und der Agent committet.
    lab.remove("src/b.txt");
    lab.remove("notiz.txt");
    lab.write("notiz.txt/teil.txt", "jetzt ein Ordner\n");
    lab.commit("feat: vom Agenten");
    stands.push((lab.save(300), lab.files()));

    // Auftrag 3: noch mehr Neues.
    fs::remove_dir_all(lab.project().join("neu")).unwrap();
    lab.write("neu", "jetzt eine Datei\n");
    lab.write("mit Leerzeichen & Ümlaut.txt", "x");
    let last = lab.files();

    for (at, i) in [(400, 0), (500, 2), (600, 1), (700, 0), (800, 1), (900, 2)] {
        let (id, files) = &stands[i];
        lab.back(id, at).unwrap();
        assert_eq!(&lab.files(), files, "Stand {i}");
    }
    assert!(!lab.has("neu/tief/leer"));
    assert_ne!(lab.files(), last);
}

#[test]
fn der_stand_von_eben_bleibt_und_macht_es_rueckgaengig() {
    let lab = Lab::with_commit();
    let before = lab.save(100);
    lab.write("a.txt", "Agent\n");
    lab.write("meins.txt", "nach dem Auftrag selbst geschrieben\n");
    let mine = lab.files();

    let safe = lab.back(&before, 200).unwrap();
    assert!(!lab.has("meins.txt"));
    assert_eq!(lab.read("a.txt"), "eins\n");

    lab.back(&safe, 300).unwrap();
    assert_eq!(lab.files(), mine);
}

#[test]
fn das_projekt_merkt_vom_festhalten_nichts() {
    let lab = Lab::with_commit();
    lab.write("a.txt", "bereit\n");
    git(&lab.project(), &["add", "a.txt"]);
    lab.write("a.txt", "bereit und weiter\n");
    lab.write("lose.txt", "x");
    let look = |lab: &Lab| {
        let p = lab.project();
        [
            git(&p, &["status", "--porcelain"]),
            git(&p, &["for-each-ref"]),
            git(&p, &["diff", "--cached"]),
            git(&p, &["count-objects"]),
        ]
    };
    let before = look(&lab);
    lab.save(100);
    assert_eq!(look(&lab), before);
}

#[test]
fn branch_und_commits_bleiben() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    lab.write("a.txt", "Agent\n");
    lab.commit("feat: vom Agenten");
    let head = git(&lab.project(), &["rev-parse", "HEAD"]);

    let look = lab.points().outlook(&lab.project(), S, &id).unwrap();
    assert_eq!((look.commits, look.other_branch), (1, None));
    lab.back(&id, 200).unwrap();
    assert_eq!(git(&lab.project(), &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&lab.project(), &["status", "--porcelain"]), " M a.txt");

    git(&lab.project(), &["switch", "-q", "-c", "anders"]);
    let look = lab.points().outlook(&lab.project(), S, &id).unwrap();
    assert_eq!(look.other_branch.as_deref(), Some("main"));
}

#[test]
fn die_vorschau_nennt_jede_datei_und_aendert_nichts() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    let unchanged = lab.points().outlook(&lab.project(), S, &id).unwrap();
    assert_eq!((unchanged.total, unchanged.files.len()), (0, 0));

    lab.write("a.txt", "Agent\n");
    lab.remove("src/b.txt");
    lab.write("z.txt", "neu\n");
    let files = lab.files();
    let look = lab.points().outlook(&lab.project(), S, &id).unwrap();
    let list: Vec<_> = look
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.fate))
        .collect();
    assert_eq!(
        list,
        [
            ("a.txt", Fate::Changes),
            ("src/b.txt", Fate::Returns),
            ("z.txt", Fate::Goes)
        ]
    );
    assert_eq!(look.total, 3);
    assert_eq!(lab.files(), files);
}

#[test]
fn ignoriertes_bleibt_auch_wenn_sich_die_regeln_aendern() {
    let lab = Lab::with_commit();
    lab.write("geheim.env", "SCHLUESSEL=1\n");
    lab.write("bau/ausgabe.js", "gebaut");
    let id = lab.save(100);
    // Der Agent nimmt die Regel heraus: Jetzt sähe die Datei neu aus.
    lab.write(".gitignore", "/bau/\n");
    lab.write("neu.txt", "neu");
    let look = lab.points().outlook(&lab.project(), S, &id).unwrap();
    assert_eq!(look.untouched, ["geheim.env"]);
    lab.back(&id, 200).unwrap();
    assert_eq!(lab.read("geheim.env"), "SCHLUESSEL=1\n");
    assert_eq!(lab.read("bau/ausgabe.js"), "gebaut");
    assert_eq!(lab.read(".gitignore"), "geheim.env\n/bau/\n");
    assert!(!lab.has("neu.txt"));
}

#[test]
fn inzwischen_ignoriertes_wird_erst_festgehalten_dann_ersetzt() {
    let lab = Lab::with_commit();
    lab.write("konfig.txt", "damals\n");
    let id = lab.save(100);
    lab.write(".gitignore", "konfig.txt\n");
    lab.write("konfig.txt", "inzwischen, und nirgends sonst\n");
    // Ein weiterer Stand, in dem die Datei nicht vorkommt.
    let between = lab.save(150);
    let now = lab.files();

    let safe = lab.back(&id, 200).unwrap();
    assert_eq!(lab.read("konfig.txt"), "damals\n");
    lab.back(&safe, 300).unwrap();
    assert_eq!(lab.files(), now);
    // Zum Stand dazwischen gehört sie nicht, also bleibt sie, wie sie ist.
    lab.write("konfig.txt", "noch neuer\n");
    lab.back(&between, 400).unwrap();
    assert_eq!(lab.read("konfig.txt"), "noch neuer\n");
}

#[test]
fn zeilenenden_und_filter_aendern_keinen_inhalt() {
    let lab = Lab::with_commit();
    lab.write(
        ".gitattributes",
        "*.txt text=auto eol=lf\n*.bin filter=lfs\n*.id ident\n",
    );
    lab.write("dos.txt", "a\r\nb\r\n");
    lab.write("gross.bin", "echter Inhalt, kein Verweis");
    lab.write("x.id", "$Id: abc $\n");
    let (id, files) = (lab.save(100), lab.files());
    for path in ["dos.txt", "gross.bin", "x.id"] {
        lab.write(path, "anders");
    }
    lab.back(&id, 200).unwrap();
    assert_eq!(lab.files(), files);
}

#[cfg(unix)]
#[test]
fn rechte_und_verweise_kommen_zurueck() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let lab = Lab::with_commit();
    let outside = lab.dir.path().join("draussen");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("b.txt"), "fremd").unwrap();
    lab.write("los.sh", "#!/bin/sh\n");
    let script = lab.project().join("los.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    symlink("a.txt", lab.project().join("verweis")).unwrap();
    let (id, files) = (lab.save(100), lab.files());

    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
    lab.remove("verweis");
    // Der Ordner wird ein Verweis nach draußen. Dort darf nichts geschehen.
    fs::remove_dir_all(lab.project().join("src")).unwrap();
    symlink(&outside, lab.project().join("src")).unwrap();
    lab.back(&id, 200).unwrap();
    assert_eq!(lab.files(), files);
    assert_eq!(fs::read_to_string(outside.join("b.txt")).unwrap(), "fremd");
}

#[test]
fn bereitgestelltes_kommt_nicht_mit_dem_naechsten_commit_zurueck() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    lab.write("a.txt", "Agent\n");
    lab.write("neu.txt", "Agent\n");
    git(&lab.project(), &["add", "-A"]);
    lab.back(&id, 200).unwrap();
    assert_eq!(git(&lab.project(), &["status", "--porcelain"]), "");
}

#[test]
fn eine_nur_bereitgestellte_fassung_bleibt() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    lab.write("a.txt", "nur bereitgestellt\n");
    git(&lab.project(), &["add", "a.txt"]);
    lab.write("a.txt", "danach weiter\n");
    lab.back(&id, 200).unwrap();
    assert_eq!(lab.read("a.txt"), "eins\n");
    assert_eq!(
        git(&lab.project(), &["show", ":a.txt"]),
        "nur bereitgestellt"
    );
}

#[test]
fn was_niemand_festgehalten_hat_wird_nicht_ueberschrieben() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    lab.remove("a.txt");
    lab.write("a.txt/bau/x", "x");
    lab.write(".gitignore", "bau\n");
    let now = lab.files();
    let err = lab.back(&id, 200).unwrap_err();
    assert_eq!(err, CheckpointError::InTheWay("a.txt/bau/x".into()));
    assert_eq!(lab.files(), now);
}

#[cfg(unix)]
#[test]
fn scheitert_es_mittendrin_sind_alle_dateien_wie_vorher() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::with_commit();
    lab.write("zu/fest.txt", "alt\n");
    let id = lab.save(100);
    lab.write("a.txt", "Agent\n");
    lab.write("neu.txt", "Agent\n");
    lab.write("zu/fest.txt", "Agent\n");
    let locked = lab.project().join("zu");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(locked.join("probe"), "").is_ok() {
        // Als root gelten die Rechte nicht.
        return;
    }
    let now = lab.files();
    let err = lab.back(&id, 200).unwrap_err();
    assert!(matches!(err, CheckpointError::Undone(_)), "{err}");
    assert_eq!(lab.files(), now);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn ein_eigenes_repository_im_projekt_bleibt_unberuehrt() {
    let lab = Lab::with_commit();
    let inner = lab.project().join("fremd");
    fs::create_dir(&inner).unwrap();
    git(&inner, &["init", "-q", "-b", "main"]);
    lab.write("fremd/x.txt", "x");
    git(&inner, &["add", "-A"]);
    git(&inner, &["commit", "-q", "-m", "x"]);
    let id = lab.save(100);
    lab.write("fremd/x.txt", "geändert");
    lab.write("a.txt", "Agent\n");
    lab.back(&id, 200).unwrap();
    assert_eq!(lab.read("fremd/x.txt"), "geändert");
    assert_eq!(lab.read("a.txt"), "eins\n");
}

#[test]
fn waehrend_eines_merges_geht_es_nicht() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    let p = lab.project();
    git(&p, &["switch", "-q", "-c", "zweig"]);
    lab.write("a.txt", "zweig\n");
    lab.commit("a");
    git(&p, &["switch", "-q", "main"]);
    lab.write("a.txt", "main\n");
    lab.commit("b");
    let merge = Command::new("git")
        // Ohne Namen bräche `git` schon vor dem Merge ab.
        .args(["-c", "user.name=Ada", "-c", "user.email=ada@example.org"])
        .args(["merge", "zweig"])
        .current_dir(&p)
        .output()
        .unwrap();
    assert!(!merge.status.success());
    assert!(p.join(".git/MERGE_HEAD").is_file(), "{merge:?}");
    assert_eq!(lab.back(&id, 200), Err(CheckpointError::Busy));
}

#[test]
fn geht_auch_ohne_commit_und_aus_einem_unterordner() {
    let lab = Lab::new();
    lab.write("teil/x.txt", "eins");
    let part = lab.project().join("teil");
    let points = lab.points();
    let id = points.create(&part, S, 100).unwrap().unwrap();
    lab.write("teil/x.txt", "zwei");
    lab.write("oben.txt", "neu");
    git(&lab.project(), &["add", "-A"]);
    points.restore(&part, S, &id, 200).unwrap();
    assert_eq!(lab.read("teil/x.txt"), "eins");
    assert!(!lab.has("oben.txt"));
    assert_eq!(git(&lab.project(), &["status", "--porcelain"]), "?? teil/");
}

#[test]
fn staende_gehoeren_zu_ihrer_sitzung() {
    let lab = Lab::with_commit();
    let id = lab.save(100);
    let points = lab.points();
    let p = lab.project();
    let unknown =
        |r: Result<_, CheckpointError>| assert_eq!(r.err(), Some(CheckpointError::Unknown));
    unknown(points.outlook(&p, "andere", &id));
    unknown(points.outlook(&p, S, "HEAD"));
    unknown(points.outlook(&p, S, &"0".repeat(40)));
    unknown(points.outlook(&p, "../x", &id));

    let plain = lab.dir.path().join("ohne-git");
    fs::create_dir(&plain).unwrap();
    assert_eq!(points.create(&plain, S, 100), Ok(None));
}

#[test]
fn mit_der_sitzung_gehen_ihre_staende() {
    let lab = Lab::with_commit();
    let points = lab.points();
    let p = lab.project();
    let day = 24 * 60 * 60;
    let one = lab.save(100);
    let two = points.create(&p, "zwei", 100).unwrap().unwrap();
    let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<HashSet<_>>();

    // Gerade erst entstanden: Der Verlauf dazu wird vielleicht noch geschrieben.
    points.sweep(&set(&["zwei"]), 200).unwrap();
    assert!(points.outlook(&p, S, &one).is_ok());
    points.sweep(&set(&["zwei"]), 101 + day).unwrap();
    assert!(points.outlook(&p, S, &one).is_err());
    assert!(points.outlook(&p, "zwei", &two).is_ok());
    // Danach geht es normal weiter.
    lab.write("a.txt", "neu\n");
    points.restore(&p, "zwei", &two, 300).unwrap();
    assert_eq!(lab.read("a.txt"), "eins\n");

    points.forget(&set(&["zwei"])).unwrap();
    assert!(points.outlook(&p, "zwei", &two).is_err());
    let left = fs::read_dir(lab.dir.path().join("staende"))
        .unwrap()
        .count();
    assert_eq!(left, 0);
}

#[test]
fn ungesichertes_vom_zurueckgehen_ist_von_eigener_arbeit_zu_unterscheiden() {
    let lab = Lab::with_commit();
    let rewound = |files: &[&str]| {
        let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
        lab.points().rewound(&lab.project(), &files)
    };
    let before = lab.save(1);
    lab.write("a.txt", "Agent\n");
    lab.write("neu.txt", "neu\n");
    lab.remove("src/b.txt");
    lab.commit("feat: Agent");
    assert_eq!(rewound(&["a.txt"]), None);

    lab.back(&before, 2).unwrap();
    lab.write("notiz.txt", "eigen\n");
    // Die gelöschte Datei ist wieder da, für Git aber neu.
    assert_eq!(
        rewound(&["a.txt", "neu.txt"]).unwrap(),
        ["a.txt", "neu.txt", "src/b.txt"]
    );
    assert_eq!(rewound(&["a.txt", "fremd.txt"]), None);

    // Danach selbst weitergeschrieben: Das ist nicht mehr nur die Rücknahme.
    lab.write("a.txt", "eigen\n");
    assert_eq!(rewound(&["a.txt", "neu.txt"]), None);
    assert_eq!(rewound(&[]), None);
}
