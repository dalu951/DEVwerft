//! Verratene Schlüssel (ADR-0142): Suche in alten Commits, Anzeige und wann ein
//! Fund erledigt ist.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::care::{LeakStore, Leaks, Verdict};
use tempfile::TempDir;

struct Lab {
    dir: TempDir,
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

impl Lab {
    fn new() -> Self {
        let lab = Self {
            dir: TempDir::new().unwrap(),
        };
        fs::create_dir(lab.project()).unwrap();
        git(&lab.project(), &["init", "-q", "-b", "main"]);
        lab.commit("README.md", "# Laden\n");
        lab
    }

    fn project(&self) -> PathBuf {
        self.dir.path().join("laden")
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("verratene-schluessel.json")
    }

    fn store(&self) -> LeakStore {
        LeakStore::new(&self.file())
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.project().join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    fn commit(&self, file: &str, text: &str) {
        self.write(file, text);
        git(&self.project(), &["add", "-A"]);
        git(&self.project(), &["commit", "-qm", file]);
    }

    fn scan(&self) -> Leaks {
        self.store().scan(&self.project()).unwrap()
    }
}

fn token() -> String {
    format!("ghp_{}Zz9Q", "a1B2".repeat(9))
}

fn line(token: &str) -> String {
    format!("const t = \"{token}\";\n")
}

#[test]
fn ein_schluessel_in_einem_alten_commit_wird_gefunden() {
    let lab = Lab::new();
    lab.commit("config.js", &format!("// Zugang\n{}", line(&token())));
    lab.commit("config.js", "const t = process.env.TOKEN;\n");

    let found = lab.scan();
    assert_eq!(found.list.len(), 1);
    assert!(!found.shallow);
    let leak = &found.list[0].leak;
    let origin = leak.origin.as_ref().unwrap();
    assert_eq!((origin.file.as_str(), origin.line), ("config.js", 2));
    assert!(leak.current.is_empty() && leak.open());
    assert_eq!(found.list[0].provider.unwrap().id, "github");

    // Höchstens die letzten vier Zeichen, in der Anzeige wie in der Ablage.
    assert_eq!(leak.tail, "Zz9Q");
    let shown = serde_json::to_string(&found).unwrap();
    let kept = fs::read_to_string(lab.file()).unwrap();
    for text in [shown, kept, format!("{:?}", leak.finding())] {
        assert!(!text.contains("ghp_") && !text.contains("2Zz9Q"), "{text}");
    }
}

#[test]
fn erledigt_erst_wenn_der_alte_gesperrt_ist() {
    let lab = Lab::new();
    lab.commit("config.js", &line(&token()));
    let id = lab.scan().list[0].leak.id.clone();
    assert_eq!(lab.scan().list[0].leak.current[0].file, "config.js");

    // Weder das Entfernen aus dem Code noch eine Markierung genügt.
    lab.commit(
        "config.js",
        &line(&token()).replace(";\n", "; // devwerft:ignore\n"),
    );
    assert_eq!(lab.scan().open().count(), 1);
    git(&lab.project(), &["rm", "-q", "config.js"]);
    git(&lab.project(), &["commit", "-qm", "weg"]);
    assert_eq!(lab.scan().open().count(), 1);
    // Auch ein umgeschriebener Verlauf nicht: Der Schlüssel gilt als bekannt.
    git(&lab.project(), &["reset", "-q", "--hard", "HEAD~3"]);
    assert_eq!(lab.scan().open().count(), 1);

    let store = lab.store();
    assert!(store.settled(&lab.project()).unwrap().is_empty());
    let after = store
        .settle(&lab.project(), &id, Some(Verdict::Revoked), 7)
        .unwrap();
    assert_eq!(after.open().count(), 0);
    assert_eq!(after.list[0].leak.settled.as_ref().unwrap().at, 7);
    assert!(store.settled(&lab.project()).unwrap().contains(&id));
    assert_eq!(lab.scan().open().count(), 0);

    // Versehentlich abgehakt: wieder öffnen.
    let again = store.settle(&lab.project(), &id, None, 8).unwrap();
    assert_eq!(again.open().count(), 1);
    let err = store.settle(&lab.project(), "gibt-es-nicht", None, 8);
    assert!(err.is_err());
}

#[test]
fn derselbe_schluessel_an_mehreren_stellen_ist_ein_fund() {
    let lab = Lab::new();
    lab.commit("a.js", &line(&token()));
    lab.commit("b.js", &format!("\n{}", line(&token())));
    let found = lab.scan();
    assert_eq!(found.list.len(), 1);
    assert_eq!(found.list[0].leak.current.len(), 2);
    assert_eq!(found.list[0].leak.origin.as_ref().unwrap().file, "a.js");
}

#[test]
fn spaeter_kommen_nur_neue_commits_dazu() {
    let lab = Lab::new();
    lab.commit("alt.js", &line(&token()));
    let first = lab.scan().list[0].leak.clone();
    let other = token().replace("Zz9Q", "Yy8P");
    git(&lab.project(), &["checkout", "-qb", "nebenbei"]);
    lab.commit("neu.js", &line(&other));
    git(&lab.project(), &["checkout", "-q", "main"]);
    let found = lab.scan();
    assert_eq!(found.open().count(), 2);
    let again = found.list.iter().find(|g| g.leak.id == first.id).unwrap();
    assert_eq!(again.leak, first);
}

#[test]
fn was_nie_in_einem_commit_stand_verschwindet_wieder() {
    let lab = Lab::new();
    lab.write("neu.js", &line(&token()));
    git(&lab.project(), &["add", "neu.js"]);
    let found = lab.scan();
    assert_eq!(found.open().count(), 1);
    assert!(found.list[0].leak.origin.is_none());
    git(&lab.project(), &["rm", "-qf", "neu.js"]);
    assert_eq!(lab.scan().list, []);
}

#[test]
fn von_anfang_an_markiertes_ist_kein_fund() {
    let lab = Lab::new();
    lab.commit("test.js", &line(&token()));
    lab.commit(
        "test.js",
        &line(&token()).replace(";\n", "; // devwerft:ignore\n"),
    );
    assert_eq!(lab.scan().list, []);
}

#[test]
fn ein_flacher_klon_sagt_dass_verlauf_fehlt() {
    let lab = Lab::new();
    lab.commit("config.js", &line(&token()));
    lab.commit("README.md", "# Neu\n");
    let copy = lab.dir.path().join("flach");
    let from = format!(
        "file://{}",
        lab.project().display().to_string().replace('\\', "/")
    );
    let from = if cfg!(windows) {
        from.replace("file://", "file:///")
    } else {
        from
    };
    git(
        lab.dir.path(),
        &["clone", "-q", "--depth", "1", &from, "flach"],
    );
    let found = lab.store().scan(&copy).unwrap();
    assert!(found.shallow);
    assert_eq!(found.open().count(), 1);
}

#[test]
fn ein_projekt_ohne_commit_und_ein_ordner_ohne_git() {
    let dir = TempDir::new().unwrap();
    let store = LeakStore::new(&dir.path().join("leaks.json"));
    assert!(store.scan(dir.path()).is_err());
    let empty = dir.path().join("leer");
    fs::create_dir(&empty).unwrap();
    git(&empty, &["init", "-q"]);
    assert_eq!(store.scan(&empty).unwrap(), Leaks::default());
}

#[test]
fn markierung_unterdrueckt_denselben_schluessel_nicht_woanders() {
    let lab = Lab::new();
    let secret = token();
    let marked = line(&secret).replace(";\n", "; // devwerft:ignore\n");
    lab.commit("docs/example.js", &marked);
    assert_eq!(lab.scan().list, []);

    // Derselbe Schlüssel in einer anderen Datei oder einer anderen Zeile wird trotzdem gemeldet.
    lab.commit("src/prod.js", &line(&secret));
    let found = lab.scan();
    assert_eq!(found.open().count(), 1);
    assert_eq!(found.list[0].leak.current[0].file, "src/prod.js");

    let lab2 = Lab::new();
    lab2.commit("app.js", &format!("{marked}\n{}", line(&secret)));
    let found2 = lab2.scan();
    assert_eq!(found2.open().count(), 1);
    assert_eq!(found2.list[0].leak.current[0].line, 3);
}

#[test]
fn spaetere_markierung_versteckt_anderen_unmarkierten_commit_nicht() {
    let lab = Lab::new();
    let secret = token();
    lab.commit("docs/example.js", &line(&secret));
    lab.commit("src/prod.js", &line(&secret));
    lab.commit(
        "docs/example.js",
        &line(&secret).replace(";\n", "; // devwerft:ignore\n"),
    );
    git(&lab.project(), &["rm", "-q", "src/prod.js"]);
    git(&lab.project(), &["commit", "-qm", "prod aufgeraeumt"]);

    let found = lab.scan();
    assert_eq!(found.open().count(), 1);
    assert_eq!(
        found.list[0].leak.origin.as_ref().unwrap().file,
        "src/prod.js"
    );
}

#[test]
fn grosse_datei_mit_ungueltigem_utf8_wird_uebersprungen() {
    let lab = Lab::new();
    let mut bytes = vec![0xff; 2 * 1024 * 1024 + 16];
    bytes.extend_from_slice(line(&token()).as_bytes());
    fs::write(lab.project().join("gross.bin"), bytes).unwrap();
    git(&lab.project(), &["add", "gross.bin"]);
    git(&lab.project(), &["commit", "-qm", "gross"]);
    assert_eq!(lab.scan().list, []);
}
