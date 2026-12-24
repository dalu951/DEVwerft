//! Versionierte Dateien zählen auch dann, wenn ihr Ordner in `.gitignore`
//! steht (ADR-0096). Git liefert sie mit jedem Klon aus.

use std::fs;
use std::path::Path;
use std::process::Command;

use devwerft_core::care::{find_secrets, scan_packages};
use devwerft_core::files::{ProjectFiles, ReplaceOptions, SearchOptions};
use devwerft_core::git::Repo;
use tempfile::TempDir;

const LOCK: &str = r#"{"lockfileVersion":3,"packages":{"":{"name":"x"},"node_modules/lodash":{"version":"4.17.15"}}}"#;

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "protocol.file.allow=always",
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.org",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `tracked` kommt trotz `.gitignore` in den Index, `loose` nicht.
fn project(ignore: &str, tracked: &[(&str, &str)], loose: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    write(root, ".gitignore", ignore);
    for (file, text) in tracked {
        write(root, file, text);
    }
    git(root, &["add", "-A", "-f"]);
    for (file, text) in loose {
        write(root, file, text);
    }
    dir
}

/// Gelesene Sperrdateien und Offenes.
fn scanned(root: &Path) -> (Vec<String>, Vec<String>) {
    let scan = scan_packages(root);
    let mut files: Vec<String> = scan.packages.into_iter().map(|p| p.file).collect();
    files.dedup();
    let open = scan
        .unchecked
        .iter()
        .map(|u| format!("{}: {:?}", u.file, u.reason))
        .collect();
    (files, open)
}

#[test]
fn versionierte_sperrdateien_in_ignorierten_ordnern_zaehlen() {
    let dir = project(
        "gen/\nnode_modules/\n",
        &[
            ("gen/web/package-lock.json", LOCK),
            ("gen/android/build.gradle.kts", "dependencies { }"),
        ],
        &[
            ("gen/lokal/package-lock.json", LOCK),
            ("node_modules/a/package-lock.json", LOCK),
        ],
    );
    let (files, open) = scanned(dir.path());
    assert_eq!(files, ["gen/web/package-lock.json"]);
    assert_eq!(open, ["gen/android/build.gradle.kts: UnknownFormat"]);
}

#[test]
fn ordnernamen_und_punktordner_verstecken_nichts_versioniertes() {
    let dir = project(
        "",
        &[
            ("build/package-lock.json", LOCK),
            (".github/actions/a/package-lock.json", LOCK),
            ("vendor/a/package-lock.json", LOCK),
            // Mitgelieferte Pakete haben keine eigene Sperrdatei.
            (
                "node_modules/b/package.json",
                r#"{"dependencies":{"c":"^1"}}"#,
            ),
        ],
        &[("dist/package-lock.json", LOCK)],
    );
    let (files, open) = scanned(dir.path());
    assert_eq!(
        files,
        [
            ".github/actions/a/package-lock.json",
            "build/package-lock.json",
            "vendor/a/package-lock.json"
        ]
    );
    assert_eq!(open, [] as [&str; 0]);
}

#[test]
fn geloeschtes_und_unterordner_eines_repositorys() {
    let dir = project(
        "",
        &[
            ("app/build/package-lock.json", LOCK),
            ("app/build/weg/package-lock.json", LOCK),
            ("build/package-lock.json", LOCK),
        ],
        &[],
    );
    fs::remove_dir_all(dir.path().join("app/build/weg")).unwrap();
    let (files, _) = scanned(&dir.path().join("app"));
    assert_eq!(files, ["build/package-lock.json"]);
}

#[test]
fn submodule_zaehlen_mit() {
    let inner = project("gen/\n", &[("gen/package-lock.json", LOCK)], &[]);
    git(inner.path(), &["commit", "-q", "-m", "a"]);
    let dir = project("extern/\n", &[], &[]);
    let from = inner.path().to_string_lossy().replace('\\', "/");
    git(
        dir.path(),
        &["submodule", "add", "-q", "-f", &from, "extern/teil"],
    );
    let (files, _) = scanned(dir.path());
    assert_eq!(files, ["extern/teil/gen/package-lock.json"]);

    // Nicht geholt: ein leerer Ordner, in dem nichts zu lesen ist.
    fs::remove_dir_all(dir.path().join("extern/teil")).unwrap();
    fs::create_dir(dir.path().join("extern/teil")).unwrap();
    assert_eq!(scanned(dir.path()).0, [] as [&str; 0]);
}

#[test]
fn unlesbarer_index_heisst_nicht_sauber() {
    let dir = project("", &[], &[]);
    fs::write(dir.path().join(".git/index"), "kaputt").unwrap();
    assert_eq!(scanned(dir.path()).1, [".git/index: Unreadable"]);
}

#[test]
fn zugangsdaten_in_ignorierten_ordnern_fallen_auf() {
    let key = format!("ghp_{}", "a1B2".repeat(9));
    let dir = project(
        "gen/\n.env\n",
        &[("gen/konfig.ts", key.as_str()), (".env", key.as_str())],
        &[("gen/lokal.ts", key.as_str())],
    );
    let found = find_secrets(&Repo::open(dir.path()).unwrap()).unwrap();
    let files: Vec<&str> = found.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(files, [".env", "gen/konfig.ts"]);
}

#[test]
fn suche_ersetzen_und_dateibaum_kennen_versioniertes() {
    let dir = project(
        "gen/\n*.log\n",
        &[("gen/a.txt", "Fund"), ("src/b.txt", "Fund")],
        &[("gen/lokal.txt", "Fund"), ("c.log", "Fund")],
    );
    let files = ProjectFiles::open(dir.path()).unwrap();
    assert_eq!(
        files.all_files(10),
        [".gitignore", "gen/a.txt", "src/b.txt"]
    );
    let result = files
        .search(&SearchOptions {
            query: "Fund".into(),
            ..Default::default()
        })
        .unwrap();
    let hits: Vec<&str> = result.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(hits, ["gen/a.txt", "src/b.txt"]);

    files
        .replace(&ReplaceOptions {
            query: "Fund".into(),
            replacement: "Neu".into(),
            ..Default::default()
        })
        .unwrap();
    let read = |file: &str| fs::read_to_string(dir.path().join(file)).unwrap();
    assert_eq!(read("gen/a.txt"), "Neu");
    assert_eq!(read("gen/lokal.txt"), "Fund");

    let entries = files.list("").unwrap();
    let dimmed: Vec<&str> = entries
        .iter()
        .filter(|e| e.ignored)
        .map(|e| e.path.as_str())
        .collect();
    assert_eq!(dimmed, ["c.log"]);
}
